import Foundation

public protocol EnvironmentProviding: Sendable {
    var environment: [String: String] { get }
}

public struct ProcessEnvironmentProvider: EnvironmentProviding, Sendable {
    public init() {}

    public var environment: [String: String] {
        ProcessInfo.processInfo.environment
    }
}

public protocol LocalDiscoveryProviding: Sendable {
    func discoverAll() async -> LocalDiscoverySnapshot
    func discoverProgressively(
        onPartial: @Sendable (LocalDiscoverySnapshot) async -> Void
    ) async -> LocalDiscoverySnapshot
    func readEnvSecret(for envVarName: String) -> String?
}

public extension LocalDiscoveryProviding {
    func discoverProgressively(
        onPartial: @Sendable (LocalDiscoverySnapshot) async -> Void
    ) async -> LocalDiscoverySnapshot {
        await discoverAll()
    }

    func readEnvSecret(for envVarName: String) -> String? { nil }
}

/// Discovers whitelisted environment API keys and local inference servers (Magpie / Ollama / LM Studio / MLX)
/// within a bounded two-phase loopback budget (`<500ms` fast hit + `800ms` slow fallback) using a proxy-isolated
/// ephemeral `URLSession`. Never sends probes to non-loopback hosts.
public struct LocalDiscoveryService: LocalDiscoveryProviding, Sendable {
    public static let defaultMagpieBaseURL = "http://127.0.0.1:3425/v1"
    public static let defaultMLXModelsURL = URL(string: "http://127.0.0.1:8080/v1/models")!
    public static let defaultLoopbackTimeout: TimeInterval = 0.8
    public static let defaultFastBudget: Duration = .milliseconds(450)
    public static let defaultTotalBudget: Duration = .milliseconds(800)

    public static let localServiceOrder: [String: Int] = [
        "magpie": 0,
        "ollama": 1,
        "lm_studio": 2,
        "mlx": 3,
    ]

    public static let whitelistedEnvVars: [(envVarName: String, providerId: String)] = [
        ("OPENAI_API_KEY", "openai"),
        ("ANTHROPIC_API_KEY", "anthropic"),
        ("GEMINI_API_KEY", "gemini"),
        ("DEEPSEEK_API_KEY", "deepseek"),
        ("DASHSCOPE_API_KEY", "dashscope"),
        ("OPENROUTER_API_KEY", "openrouter"),
    ]

    public let environmentProvider: any EnvironmentProviding
    public let core: any ModelHubCoreClient
    public let session: URLSession
    public let homeDirectoryURL: URL
    public let magpieBaseURLOverride: URL?
    public let ollamaTagsURL: URL
    public let lmStudioModelsURL: URL
    public let mlxModelsURL: URL
    public let fastBudget: Duration
    public let totalBudget: Duration

    public static func makeProbeSessionConfiguration(
        timeoutInterval: TimeInterval = defaultLoopbackTimeout,
        protocolClasses: [AnyClass]? = nil
    ) -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        config.waitsForConnectivity = false
        config.timeoutIntervalForRequest = timeoutInterval
        config.timeoutIntervalForResource = timeoutInterval
        if let protocolClasses {
            config.protocolClasses = protocolClasses
        }
        return config
    }

    public static func defaultHomeDirectoryURL() -> URL {
        #if os(macOS)
        return FileManager.default.homeDirectoryForCurrentUser
        #else
        return URL(fileURLWithPath: NSHomeDirectory(), isDirectory: true)
        #endif
    }

    public init(
        environmentProvider: any EnvironmentProviding = ProcessEnvironmentProvider(),
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        session: URLSession? = nil,
        homeDirectoryURL: URL = LocalDiscoveryService.defaultHomeDirectoryURL(),
        magpieBaseURL: URL? = nil,
        ollamaTagsURL: URL = URL(string: "http://127.0.0.1:11434/api/tags")!,
        lmStudioModelsURL: URL = URL(string: "http://127.0.0.1:1234/v1/models")!,
        mlxModelsURL: URL = LocalDiscoveryService.defaultMLXModelsURL,
        fastBudget: Duration = LocalDiscoveryService.defaultFastBudget,
        totalBudget: Duration = LocalDiscoveryService.defaultTotalBudget
    ) {
        self.environmentProvider = environmentProvider
        self.core = core
        self.session = session ?? URLSession(configuration: Self.makeProbeSessionConfiguration())
        self.homeDirectoryURL = homeDirectoryURL
        self.magpieBaseURLOverride = magpieBaseURL
        self.ollamaTagsURL = ollamaTagsURL
        self.lmStudioModelsURL = lmStudioModelsURL
        self.mlxModelsURL = mlxModelsURL
        self.fastBudget = min(fastBudget, totalBudget)
        self.totalBudget = totalBudget
    }

    /// Ensures probe requests stay strictly on local loopback (`127.0.0.1` / `localhost` / `::1`).
    public static func isLoopbackURL(_ url: URL) -> Bool {
        guard let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              let scheme = components.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = components.host?.lowercased() else {
            return false
        }
        return host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
    }

    /// Resolves Magpie gateway base URL with priority:
    /// 1. `MAGPIE_BASE_URL` env var
    /// 2. `~/.config/magpie/gateway.json` (`{"addr": "127.0.0.1:3425"}`)
    /// 3. Default `http://127.0.0.1:3425/v1`
    public func resolveMagpieBaseURL() -> String {
        if let overrideURL = magpieBaseURLOverride,
           let normalized = Self.normalizeMagpieBaseURL(overrideURL.absoluteString, core: core) {
            return normalized
        }

        if let envBase = environmentProvider.environment["MAGPIE_BASE_URL"]?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !envBase.isEmpty,
           let normalized = Self.normalizeMagpieBaseURL(envBase, core: core) {
            return normalized
        }

        let gatewayFile = homeDirectoryURL
            .appendingPathComponent(".config", isDirectory: true)
            .appendingPathComponent("magpie", isDirectory: true)
            .appendingPathComponent("gateway.json", isDirectory: false)
        if let data = try? Data(contentsOf: gatewayFile),
           let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let rawAddr = json["addr"] as? String,
           let normalized = Self.normalizeMagpieBaseURL(rawAddr, core: core) {
            return normalized
        }

        return Self.defaultMagpieBaseURL
    }

    public static func normalizeMagpieBaseURL(
        _ raw: String,
        core: any ModelHubCoreClient
    ) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let withScheme: String
        let lower = trimmed.lowercased()
        if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
            withScheme = trimmed
        } else if trimmed.contains("://") {
            return nil
        } else if trimmed.hasPrefix(":") {
            withScheme = "http://127.0.0.1\(trimmed)"
        } else {
            withScheme = "http://\(trimmed)"
        }

        let rewritten: String
        if var components = URLComponents(string: withScheme),
           components.host == "0.0.0.0" {
            components.host = "127.0.0.1"
            rewritten = components.string ?? withScheme
        } else {
            rewritten = withScheme
        }

        guard var normalized = try? core.normalizeBaseURL(rewritten) else {
            return nil
        }
        if normalized.hasSuffix("/models") {
            normalized.removeLast("/models".count)
            while normalized.hasSuffix("/") {
                normalized.removeLast()
            }
        }

        let path = URLComponents(string: normalized)?.path ?? ""
        if path.isEmpty || path == "/" {
            return "\(normalized)/v1"
        }
        return normalized
    }

    public func readEnvSecret(for envVarName: String) -> String? {
        guard Self.whitelistedEnvVars.contains(where: { $0.envVarName == envVarName }) else {
            return nil
        }
        let raw = environmentProvider.environment[envVarName]?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let raw, !raw.isEmpty else { return nil }
        return raw
    }

    public func discoverAll() async -> LocalDiscoverySnapshot {
        await discoverProgressively(onPartial: { _ in })
    }

    public func discoverProgressively(
        onPartial: @Sendable (LocalDiscoverySnapshot) async -> Void
    ) async -> LocalDiscoverySnapshot {
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)

        #if os(macOS)
        let envDiscoveries = scanEnvironmentKeys()
        let localServices = await probeLocalServicesWithBudget(
            envKeys: envDiscoveries,
            discoveredAtMs: nowMs,
            onPartial: onPartial
        )
        return LocalDiscoverySnapshot(
            envKeys: envDiscoveries,
            localServices: localServices,
            discoveredAtMs: nowMs
        )
        #else
        return LocalDiscoverySnapshot(
            envKeys: [],
            localServices: [],
            discoveredAtMs: nowMs
        )
        #endif
    }

    // MARK: - Internal Helpers

    private func scanEnvironmentKeys() -> [EnvKeyDiscovery] {
        let env = environmentProvider.environment
        let presetsById = Dictionary(uniqueKeysWithValues: core.listPresets().map { ($0.providerId, $0) })

        var results: [EnvKeyDiscovery] = []
        for (varName, providerId) in Self.whitelistedEnvVars {
            guard let rawValue = env[varName]?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !rawValue.isEmpty else {
                continue
            }
            let masked = core.maskApiKey(rawValue)
            let preset = presetsById[providerId]
            results.append(
                EnvKeyDiscovery(
                    envVarName: varName,
                    providerId: providerId,
                    displayName: preset?.displayName ?? providerId,
                    protocolFamily: preset?.protocolFamily ?? .openAICompatible,
                    defaultBaseURL: preset?.defaultBaseURL ?? "",
                    defaultModelId: "",
                    maskedPreview: masked
                )
            )
        }
        return results
    }

    private func resolveMagpieBearerToken() -> String {
        if let token = environmentProvider.environment["MAGPIE_API_KEY"]?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !token.isEmpty {
            return token
        }
        return "magpie"
    }

    private func probeLocalServicesWithBudget(
        envKeys: [EnvKeyDiscovery],
        discoveredAtMs: Int64,
        onPartial: @Sendable (LocalDiscoverySnapshot) async -> Void
    ) async -> [LocalServiceDiscovery] {
        enum ProbeOutcome: Sendable {
            case service(LocalServiceDiscovery?)
            case fastBudgetReached
            case budgetExpired
        }

        let magpieBase = resolveMagpieBaseURL()
        let magpieToken = resolveMagpieBearerToken()
        let ollamaURL = ollamaTagsURL
        let lmURL = lmStudioModelsURL
        let mlxURL = mlxModelsURL
        let sessionRef = session
        let coreRef = core
        let fast = fastBudget
        let budget = totalBudget
        let totalProbeCount = 4

        let collected = await withTaskGroup(of: ProbeOutcome.self, returning: [LocalServiceDiscovery].self) { group in
            group.addTask {
                let result = await Self.probeMagpie(
                    baseURL: magpieBase,
                    bearerToken: magpieToken,
                    session: sessionRef,
                    core: coreRef
                )
                return .service(result)
            }
            group.addTask {
                let result = await Self.probeOllama(url: ollamaURL, session: sessionRef, core: coreRef)
                return .service(result)
            }
            group.addTask {
                let result = await Self.probeOpenAICompatLocal(
                    providerId: "lm_studio",
                    displayName: "LM Studio（本机）",
                    url: lmURL,
                    session: sessionRef,
                    core: coreRef
                )
                return .service(result)
            }
            group.addTask {
                let result = await Self.probeOpenAICompatLocal(
                    providerId: "mlx",
                    displayName: "MLX（本机）",
                    url: mlxURL,
                    session: sessionRef,
                    core: coreRef
                )
                return .service(result)
            }
            group.addTask {
                try? await Task.sleep(for: fast)
                return .fastBudgetReached
            }
            group.addTask {
                try? await Task.sleep(for: budget)
                return .budgetExpired
            }

            var services: [LocalServiceDiscovery] = []
            var completedProbes = 0
            var lastEmittedCount = 0

            for await outcome in group {
                switch outcome {
                case let .service(discovery):
                    completedProbes += 1
                    if let discovery {
                        services.append(discovery)
                        if completedProbes < totalProbeCount {
                            let sorted = Self.sortedServices(services)
                            lastEmittedCount = sorted.count
                            await onPartial(
                                LocalDiscoverySnapshot(
                                    envKeys: envKeys,
                                    localServices: sorted,
                                    discoveredAtMs: discoveredAtMs
                                )
                            )
                        }
                    }
                    if completedProbes >= totalProbeCount {
                        group.cancelAll()
                        return services
                    }
                case .fastBudgetReached:
                    if !services.isEmpty && services.count > lastEmittedCount {
                        let sorted = Self.sortedServices(services)
                        lastEmittedCount = sorted.count
                        await onPartial(
                            LocalDiscoverySnapshot(
                                envKeys: envKeys,
                                localServices: sorted,
                                discoveredAtMs: discoveredAtMs
                            )
                        )
                    }
                case .budgetExpired:
                    group.cancelAll()
                    return services
                }
            }
            return services
        }

        return Self.sortedServices(collected)
    }

    private static func sortedServices(_ services: [LocalServiceDiscovery]) -> [LocalServiceDiscovery] {
        services.sorted { (localServiceOrder[$0.providerId] ?? 99) < (localServiceOrder[$1.providerId] ?? 99) }
    }

    private static func probeMagpie(
        baseURL: String,
        bearerToken: String,
        session: URLSession,
        core: any ModelHubCoreClient
    ) async -> LocalServiceDiscovery? {
        guard let url = URL(string: "\(baseURL)/models"), isLoopbackURL(url) else {
            return nil
        }
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = defaultLoopbackTimeout
        request.setValue("Bearer \(bearerToken)", forHTTPHeaderField: "Authorization")

        let clock = ContinuousClock()
        let start = clock.now
        do {
            let (data, response) = try await session.data(for: request)
            try Task.checkCancellation()
            guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
                  let body = String(data: data, encoding: .utf8) else {
                return nil
            }
            guard case let .success(models) = core.parseModelsResponse(
                protocolFamily: .openAICompatible,
                rawBody: body
            ) else {
                return nil
            }
            let latencyMs = durationMilliseconds(start.duration(to: clock.now))
            return LocalServiceDiscovery(
                providerId: "magpie",
                displayName: "Magpie 本机网关",
                protocolFamily: .openAICompatible,
                baseURL: baseURL,
                models: models,
                latencyMs: latencyMs
            )
        } catch {
            return nil
        }
    }

    private static func probeOllama(
        url: URL,
        session: URLSession,
        core: any ModelHubCoreClient
    ) async -> LocalServiceDiscovery? {
        guard isLoopbackURL(url) else {
            return nil
        }
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = defaultLoopbackTimeout

        let clock = ContinuousClock()
        let start = clock.now
        do {
            let (data, response) = try await session.data(for: request)
            try Task.checkCancellation()
            guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
                  let body = String(data: data, encoding: .utf8) else {
                return nil
            }
            guard case let .success(models) = core.parseOllamaTagsResponse(rawBody: body) else {
                return nil
            }
            let latencyMs = durationMilliseconds(start.duration(to: clock.now))
            let chatBaseURL = deriveBaseURL(fromProbeURL: url, strippingSuffix: "/api/tags")
            return LocalServiceDiscovery(
                providerId: "ollama",
                displayName: "Ollama（本机）",
                protocolFamily: .openAICompatible,
                baseURL: chatBaseURL,
                models: models,
                latencyMs: latencyMs
            )
        } catch {
            return nil
        }
    }

    private static func probeOpenAICompatLocal(
        providerId: String,
        displayName: String,
        url: URL,
        session: URLSession,
        core: any ModelHubCoreClient
    ) async -> LocalServiceDiscovery? {
        guard isLoopbackURL(url) else {
            return nil
        }
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = defaultLoopbackTimeout

        let clock = ContinuousClock()
        let start = clock.now
        do {
            let (data, response) = try await session.data(for: request)
            try Task.checkCancellation()
            guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
                  let body = String(data: data, encoding: .utf8) else {
                return nil
            }
            guard case let .success(models) = core.parseModelsResponse(
                protocolFamily: .openAICompatible,
                rawBody: body
            ) else {
                return nil
            }
            let latencyMs = durationMilliseconds(start.duration(to: clock.now))
            let chatBaseURL = deriveBaseURL(fromProbeURL: url, strippingSuffix: "/models")
            return LocalServiceDiscovery(
                providerId: providerId,
                displayName: displayName,
                protocolFamily: .openAICompatible,
                baseURL: chatBaseURL,
                models: models,
                latencyMs: latencyMs
            )
        } catch {
            return nil
        }
    }

    private static func deriveBaseURL(fromProbeURL url: URL, strippingSuffix suffix: String) -> String {
        var raw = url.absoluteString
        if raw.hasSuffix(suffix) {
            raw.removeLast(suffix.count)
            if suffix == "/api/tags" {
                return "\(raw)/v1"
            }
            return raw
        }
        return raw
    }

    private static func durationMilliseconds(_ duration: Duration) -> Int {
        let components = duration.components
        let ms = Int(components.seconds) * 1000 + Int(components.attoseconds / 1_000_000_000_000_000)
        return max(1, ms)
    }
}
