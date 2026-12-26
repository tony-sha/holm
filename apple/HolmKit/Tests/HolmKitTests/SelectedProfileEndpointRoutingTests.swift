import Darwin
import Foundation
import Synchronization
import Testing

@testable import HolmKit

// MARK: - Real loopback recording endpoints

/// One recorded HTTP request received by a `LoopbackRecordingEndpoint`.
struct RoutingHit: Sendable, Equatable {
    let method: String
    let path: String
    let host: String
    let body: String
}

/// A tiny real HTTP/1.1 server bound to `127.0.0.1:0` (ephemeral port).
///
/// Unlike a `URLProtocol` stub, this binds an actual local TCP endpoint, so a test can prove
/// the request was physically delivered to the selected port and to no other endpoint.
/// It answers every request with a minimal non-streaming OpenAI-compatible chat completion.
final class LoopbackRecordingEndpoint: @unchecked Sendable {
    let port: UInt16
    let baseURL: String

    private let listenFD: Int32
    private let hitsLock = Mutex<[RoutingHit]>([])
    private let runningLock = Mutex(true)

    init() throws {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw NSError(domain: "LoopbackRecordingEndpoint", code: Int(errno), userInfo: [NSLocalizedDescriptionKey: "socket() failed"])
        }

        var reuse: Int32 = 1
        _ = setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &reuse, socklen_t(MemoryLayout<Int32>.size))

        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = 0 // ephemeral port; 0 is byte-order agnostic
        _ = inet_pton(AF_INET, "127.0.0.1", &address.sin_addr)

        let bindResult = withUnsafePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPointer in
                bind(fd, sockaddrPointer, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard bindResult == 0 else {
            let code = errno
            close(fd)
            throw NSError(domain: "LoopbackRecordingEndpoint", code: Int(code), userInfo: [NSLocalizedDescriptionKey: "bind() failed"])
        }

        guard listen(fd, 16) == 0 else {
            let code = errno
            close(fd)
            throw NSError(domain: "LoopbackRecordingEndpoint", code: Int(code), userInfo: [NSLocalizedDescriptionKey: "listen() failed"])
        }

        var bound = sockaddr_in()
        var boundLength = socklen_t(MemoryLayout<sockaddr_in>.size)
        let nameResult = withUnsafeMutablePointer(to: &bound) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPointer in
                getsockname(fd, sockaddrPointer, &boundLength)
            }
        }
        guard nameResult == 0 else {
            let code = errno
            close(fd)
            throw NSError(domain: "LoopbackRecordingEndpoint", code: Int(code), userInfo: [NSLocalizedDescriptionKey: "getsockname() failed"])
        }

        self.port = UInt16(bigEndian: bound.sin_port)
        self.baseURL = "http://127.0.0.1:\(self.port)"
        self.listenFD = fd

        Thread.detachNewThread { [weak self] in
            self?.acceptLoop()
        }
    }

    func hits() -> [RoutingHit] {
        hitsLock.withLock { $0 }
    }

    func stop() {
        runningLock.withLock { $0 = false }
        shutdown(listenFD, SHUT_RDWR)
        close(listenFD)
    }

    // MARK: - Server loop

    private func acceptLoop() {
        while runningLock.withLock({ $0 }) {
            var clientAddress = sockaddr_in()
            var clientLength = socklen_t(MemoryLayout<sockaddr_in>.size)
            let clientFD = withUnsafeMutablePointer(to: &clientAddress) { pointer in
                pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPointer in
                    accept(listenFD, sockaddrPointer, &clientLength)
                }
            }
            if clientFD < 0 {
                if !runningLock.withLock({ $0 }) { break }
                // Transient accept error; brief backoff before retrying.
                usleep(10_000)
                continue
            }
            handle(clientFD)
            close(clientFD)
        }
    }

    private func handle(_ clientFD: Int32) {
        var timeout = timeval(tv_sec: 5, tv_usec: 0)
        _ = setsockopt(clientFD, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))

        let delimiter = Data("\r\n\r\n".utf8)
        var buffer = [UInt8](repeating: 0, count: 4096)
        var received = Data()

        // Read until the header terminator is present.
        while received.range(of: delimiter) == nil {
            let count = read(clientFD, &buffer, buffer.count)
            if count <= 0 { return }
            received.append(buffer, count: count)
            if received.count > 1_000_000 { return }
        }

        guard let headerRange = received.range(of: delimiter) else { return }
        let headerData = received.subdata(in: 0..<headerRange.upperBound)
        var body = received.subdata(in: headerRange.upperBound..<received.count)
        let headerText = String(data: headerData, encoding: .utf8) ?? ""

        var contentLength = 0
        for line in headerText.split(separator: "\r\n") {
            let lower = line.lowercased()
            if lower.hasPrefix("content-length:") {
                let value = line.split(separator: ":", maxSplits: 1).last?
                    .trimmingCharacters(in: .whitespaces) ?? ""
                contentLength = Int(value) ?? 0
            }
        }

        while body.count < contentLength {
            let count = read(clientFD, &buffer, buffer.count)
            if count <= 0 { break }
            body.append(buffer, count: count)
        }

        let requestLine = headerText.split(separator: "\r\n").first.map(String.init) ?? ""
        let requestParts = requestLine.split(separator: " ")
        let method = requestParts.first.map(String.init) ?? ""
        let path = requestParts.count > 1 ? String(requestParts[1]) : ""
        let host = headerText
            .split(separator: "\r\n")
            .first { $0.lowercased().hasPrefix("host:") }
            .map { line in
                line.split(separator: ":", maxSplits: 1).last?
                    .trimmingCharacters(in: .whitespaces) ?? ""
            } ?? ""

        let bodyText = String(data: body, encoding: .utf8) ?? ""
        hitsLock.withLock {
            $0.append(RoutingHit(method: method, path: path, host: host, body: bodyText))
        }

        let responseBody = #"{"id":"chatcmpl-routing","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#
        let response = "HTTP/1.1 200 OK\r\n" +
            "Content-Type: application/json\r\n" +
            "Content-Length: \(responseBody.utf8.count)\r\n" +
            "Connection: close\r\n\r\n" +
            responseBody
        writeAll(clientFD, data: Data(response.utf8))
    }

    private func writeAll(_ fd: Int32, data: Data) {
        data.withUnsafeBytes { rawBuffer in
            guard let baseAddress = rawBuffer.baseAddress else { return }
            var offset = 0
            while offset < data.count {
                let written = write(fd, baseAddress.advanced(by: offset), data.count - offset)
                if written <= 0 { return }
                offset += written
            }
        }
    }
}

private struct RoutingSecretStore: SecretStore, Sendable {
    func saveSecret(_ value: String, for account: String) throws {}
    func loadSecret(for account: String) throws -> String? { nil }
    func deleteSecret(for account: String) throws {}
}

// MARK: - Tests

@Suite("Selected profile endpoint routing", .serialized)
struct SelectedProfileEndpointRoutingTests {
    private func makeSnapshot(profileID: String, baseURL: String, modelID: String) -> ActiveProfileSnapshotBox.Snapshot {
        ActiveProfileSnapshotBox.Snapshot(
            profileId: profileID,
            protocolFamily: .openAICompatible,
            baseURL: baseURL,
            modelId: modelID,
            requiresAPIKey: false,
            temperature: 0.2,
            secretAccount: ""
        )
    }

    private func omittedProfileParams() -> AgentChatRequestParams {
        // Mirrors HolmAgentSession's main loop: baseURL/modelId are deliberately omitted so the
        // transport resolves the active profile snapshot.
        AgentChatRequestParams(
            systemPrompt: "You are a routing test.",
            messages: [AgentChatMessage(role: .user, contentText: "hi")],
            stream: false
        )
    }

    @Test("Default params leave baseURL/modelId empty so the active profile is authoritative")
    func defaultParamsResolveToEmpty() {
        let params = AgentChatRequestParams(
            systemPrompt: "sys",
            messages: [AgentChatMessage(role: .user, contentText: "hi")]
        )
        #expect(params.baseURL == "")
        #expect(params.modelId == "")
    }

    @Test("Ordinary session requests go to the selected profile endpoint; switching profiles reroutes; explicit baseURL wins")
    func omittedParamsRouteToSelectedEndpointAndSwitchReroutes() async throws {
        let endpointA = try LoopbackRecordingEndpoint()
        let endpointB = try LoopbackRecordingEndpoint()
        defer {
            endpointA.stop()
            endpointB.stop()
        }

        let box = ActiveProfileSnapshotBox()
        let transport = LiveAgentSseTransport(
            snapshotProvider: { box.current() },
            secretStore: RoutingSecretStore()
        )

        // 1. Profile A selected -> the omitted-baseURL normal-session request must hit A only.
        box.update(makeSnapshot(
            profileID: "routing-profile-a",
            baseURL: endpointA.baseURL + "/v1",
            modelID: "routing-model-a"
        ))

        let responseA = try await transport.send(request: omittedProfileParams()) { _ in }
        #expect(responseA.text == "ok")

        let hitsA1 = endpointA.hits()
        #expect(hitsA1.count == 1)
        #expect(endpointB.hits().isEmpty)
        let hitA = try #require(hitsA1.first)
        #expect(hitA.method == "POST")
        #expect(hitA.path == "/v1/chat/completions")
        #expect(hitA.host.contains(String(endpointA.port)))
        let bodyA = try #require(JSONSerialization.jsonObject(with: Data(hitA.body.utf8)) as? [String: Any])
        #expect(bodyA["model"] as? String == "routing-model-a")

        // 2. Switch the active profile to B -> the next request must hit B only; A stays at one.
        box.update(makeSnapshot(
            profileID: "routing-profile-b",
            baseURL: endpointB.baseURL + "/v1",
            modelID: "routing-model-b"
        ))

        let responseB = try await transport.send(request: omittedProfileParams()) { _ in }
        #expect(responseB.text == "ok")

        let hitsB1 = endpointB.hits()
        #expect(hitsB1.count == 1)
        #expect(endpointA.hits().count == 1)
        let hitB = try #require(hitsB1.first)
        #expect(hitB.path == "/v1/chat/completions")
        #expect(hitB.host.contains(String(endpointB.port)))
        let bodyB = try #require(JSONSerialization.jsonObject(with: Data(hitB.body.utf8)) as? [String: Any])
        #expect(bodyB["model"] as? String == "routing-model-b")

        // 3. Explicit baseURL/modelId take precedence over the selected profile (now B).
        let explicit = AgentChatRequestParams(
            baseURL: endpointA.baseURL + "/v1",
            modelId: "explicit-model-a",
            systemPrompt: "sys",
            messages: [AgentChatMessage(role: .user, contentText: "hi")],
            stream: false
        )
        let responseExplicit = try await transport.send(request: explicit) { _ in }
        #expect(responseExplicit.text == "ok")

        #expect(endpointA.hits().count == 2)
        #expect(endpointB.hits().count == 1)
        let explicitHit = try #require(endpointA.hits().last)
        let explicitBody = try #require(JSONSerialization.jsonObject(with: Data(explicitHit.body.utf8)) as? [String: Any])
        #expect(explicitBody["model"] as? String == "explicit-model-a")
        #expect(explicitHit.host.contains(String(endpointA.port)))
    }
}
