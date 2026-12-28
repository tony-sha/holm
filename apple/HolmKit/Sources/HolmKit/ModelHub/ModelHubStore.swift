import CryptoKit
import Foundation
import Observation
import Synchronization

/// Thread-safe snapshot box for privacy-first web search settings (read by `HolmAgentSession` off `@MainActor`).
public final class WebSearchConfigBox: Sendable {
    private let state: Mutex<AgentWebSearchConfigSnapshot>

    public init(_ initial: AgentWebSearchConfigSnapshot = AgentWebSearchConfigSnapshot()) {
        self.state = Mutex(initial)
    }

    public func current() -> AgentWebSearchConfigSnapshot {
        state.withLock { $0 }
    }

    public func update(_ snapshot: AgentWebSearchConfigSnapshot) {
        state.withLock { $0 = snapshot }
    }
}

// MARK: - Key Sniffing & Anti-Accidental-Overwrite Controller

public enum KeySniffAction: Sendable, Equatable {
    case ignored
    case none
    case matchedCurrentProvider
    case autoSwitchPreset(providerId: String)
    case suggestSwitchChip(providerId: String)
    case showAmbiguousChips(candidateProviderIds: [String])
}

@Observable
@MainActor
public final class KeySniffController {
    public private(set) var isProgrammaticKeyUpdate: Bool = false
    public private(set) var lastLoadedKeyValue: String = ""
    public private(set) var pendingProviderSwitch: ProviderPresetInfo?
    public private(set) var ambiguousCandidateIds: [String] = []
    public private(set) var lastSniffResult: KeySniffResult?

    public init() {}

    /// Marks the start of a programmatic field backfill (opening settings, switching profile)
    /// so `onChange` does not treat loaded secrets as a user paste event.
    public func beginProgrammaticBackfill(key: String) {
        isProgrammaticKeyUpdate = true
        lastLoadedKeyValue = key
        pendingProviderSwitch = nil
        ambiguousCandidateIds = []
        lastSniffResult = nil
    }

    public func endProgrammaticBackfill() {
        isProgrammaticKeyUpdate = false
    }

    public func clearSuggestions() {
        pendingProviderSwitch = nil
        ambiguousCandidateIds = []
    }

    @discardableResult
    public func evaluateUserKeyEdit(
        _ newValue: String,
        currentProviderId: String,
        hasExistingNonEmptyProfile: Bool,
        presets: [ProviderPresetInfo],
        core: any ModelHubCoreClient
    ) -> KeySniffAction {
        if isProgrammaticKeyUpdate || newValue == lastLoadedKeyValue {
            return .ignored
        }

        let result = core.sniffApiKey(newValue)
        lastSniffResult = result

        switch result.matchKind {
        case .empty, .unknown:
            pendingProviderSwitch = nil
            ambiguousCandidateIds = []
            return .none

        case let .exact(targetProviderId):
            ambiguousCandidateIds = []
            if targetProviderId == currentProviderId {
                pendingProviderSwitch = nil
                return .matchedCurrentProvider
            }
            if !hasExistingNonEmptyProfile {
                pendingProviderSwitch = nil
                return .autoSwitchPreset(providerId: targetProviderId)
            }
            pendingProviderSwitch = presets.first(where: { $0.providerId == targetProviderId })
            return .suggestSwitchChip(providerId: targetProviderId)

        case let .ambiguous(candidateProviderIds):
            pendingProviderSwitch = nil
            let trimmed = newValue.trimmingCharacters(in: .whitespacesAndNewlines)
            var ordered = candidateProviderIds
            if trimmed.hasPrefix("sk-proj-"),
               let idx = ordered.firstIndex(of: "openai"),
               idx != 0 {
                ordered.remove(at: idx)
                ordered.insert("openai", at: 0)
            }
            ambiguousCandidateIds = ordered
            return .showAmbiguousChips(candidateProviderIds: ordered)
        }
    }
}

// MARK: - ModelHubStore

@Observable
@MainActor
public final class ModelHubStore {
    public nonisolated static let legacyPresetDefaultsKey = "holm.byok.preset"
    public nonisolated static let legacyBaseURLDefaultsKey = "holm.byok.baseURL"
    public nonisolated static let legacyModelDefaultsKey = "holm.byok.model"
    public nonisolated static let localProviderIds: Set<String> = ["local_gateway", "ollama", "lm_studio", "mlx"]

    public nonisolated static func isLocalProviderId(_ providerId: String) -> Bool {
        localProviderIds.contains(providerId)
    }

    public nonisolated static var isMacOSPlatform: Bool {
        #if os(macOS)
        return true
        #else
        return false
        #endif
    }

    /// Only macOS loopback local-engine endpoints rely on `discoverySnapshot.localServices` for `.offline` gating.
    /// iOS and non-loopback LAN endpoints do not run macOS loopback discovery and must not be locked in `.offline`.
    public nonisolated static func requiresLocalDiscoveryLiveness(
        isLocalProvider: Bool,
        normalizedBaseURL: String,
        isMacOS: Bool = ModelHubStore.isMacOSPlatform
    ) -> Bool {
        guard isMacOS, isLocalProvider, let url = URL(string: normalizedBaseURL) else {
            return false
        }
        return LocalDiscoveryService.isLoopbackURL(url)
    }

    private nonisolated static let legacyCamelCaseMapping: [String: String] = [
        "openAI": "openai",
        "deepSeek": "deepseek",
        "openRouter": "openrouter",
        "ollama": "ollama",
    ]

    private static let sensitiveHeaderKeywords: [String] = [
        "authorization",
        "api-key",
        "apikey",
        "token",
        "secret",
        "password",
        "credential",
    ]

    public private(set) var profiles: [ModelProfile] = []
    public private(set) var activeProfileId: String?
    public private(set) var readinessByProfileId: [String: ReadinessState] = [:]
    public private(set) var discoverySnapshot: LocalDiscoverySnapshot = .empty
    public private(set) var isDiscovering: Bool = false
    public private(set) var modelsByCacheKey: [String: CachedModelList] = [:]
    public private(set) var modelFetchErrorsByCacheKey: [String: LlmMappedError] = [:]
    public private(set) var refreshingCacheKeys: Set<String> = []
    public private(set) var presets: [ProviderPresetInfo]
    public private(set) var signingMode: CodeSigningMode

    /// On-device privacy-first web search toggle (default ON, persisted in UserDefaults only — zero SQLite/sync).
    public var isWebSearchEnabled: Bool = true {
        didSet {
            userDefaults.set(isWebSearchEnabled, forKey: AgentWebSearchDefaultsKeys.enabled)
            syncWebSearchConfigSnapshot()
        }
    }

    /// Selected public search provider (`duckduckgo` zero-key default, or optional Tavily / Brave key).
    public var webSearchProvider: WebSearchProviderKind = .duckDuckGo {
        didSet {
            userDefaults.set(webSearchProvider.rawValue, forKey: AgentWebSearchDefaultsKeys.provider)
            syncWebSearchConfigSnapshot()
        }
    }

    /// Optional hint to prefer provider-native search when supported by the active model channel.
    public var preferModelNativeWebSearch: Bool = false {
        didSet {
            userDefaults.set(preferModelNativeWebSearch, forKey: AgentWebSearchDefaultsKeys.preferNative)
            syncWebSearchConfigSnapshot()
        }
    }

    /// Local-only voice transcription preferences (persisted in UserDefaults, never synced or in SQLite).
    public var voiceTranscriptionConfig: VoiceTranscriptionConfig = VoiceTranscriptionConfig() {
        didSet {
            VoiceTranscriptionConfigBox.save(voiceTranscriptionConfig, to: userDefaults)
            voiceTranscriptionConfigBox.update(voiceTranscriptionConfig)
        }
    }

    /// Transcription models discovered for the currently active profile's endpoint (cleared on endpoint/credential change).
    public private(set) var discoveredTranscriptionModels: [String] = []
    public private(set) var isRefreshingTranscriptionModels: Bool = false
    public private(set) var transcriptionModelDiscoveryError: String?

    public let core: any ModelHubCoreClient
    public let secretStore: any SecretStore
    public let discoveryService: any LocalDiscoveryProviding
    public let httpClient: LlmHttpClient
    public let activeSnapshotBox: ActiveProfileSnapshotBox
    public let webSearchConfigBox: WebSearchConfigBox
    public let voiceTranscriptionConfigBox: VoiceTranscriptionConfigBox
    public let profilesFileURL: URL

    private let userDefaults: UserDefaults
    private let ollamaTagsSession: URLSession
    private let nowMsProvider: @Sendable () -> Int64
    private var lastErrorByProfileId: [String: LlmMappedError] = [:]
    private var lastVoiceEndpointIdentity: String = ""

    public init(
        secretStore: any SecretStore,
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        discoveryService: any LocalDiscoveryProviding = LocalDiscoveryService(),
        httpClient: LlmHttpClient? = nil,
        ollamaTagsSession: URLSession? = nil,
        profilesDirectoryURL: URL? = nil,
        userDefaults: UserDefaults = .standard,
        signingStatusProvider: any SigningStatusProvider = MacSecuritySigningStatusProvider(),
        activeSnapshotBox: ActiveProfileSnapshotBox = ActiveProfileSnapshotBox(),
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) }
    ) {
        self.secretStore = secretStore
        self.core = core
        self.discoveryService = discoveryService
        self.activeSnapshotBox = activeSnapshotBox
        self.userDefaults = userDefaults

        let initialWebSearchEnabled: Bool = if userDefaults.object(forKey: AgentWebSearchDefaultsKeys.enabled) == nil {
            true
        } else {
            userDefaults.bool(forKey: AgentWebSearchDefaultsKeys.enabled)
        }
        let initialWebSearchProvider = userDefaults
            .string(forKey: AgentWebSearchDefaultsKeys.provider)
            .flatMap(WebSearchProviderKind.init(rawValue:)) ?? .duckDuckGo
        let initialPreferNative = userDefaults.bool(forKey: AgentWebSearchDefaultsKeys.preferNative)
        self.isWebSearchEnabled = initialWebSearchEnabled
        self.webSearchProvider = initialWebSearchProvider
        self.preferModelNativeWebSearch = initialPreferNative
        self.webSearchConfigBox = WebSearchConfigBox(
            AgentWebSearchConfigSnapshot(
                isEnabled: initialWebSearchEnabled,
                provider: initialWebSearchProvider,
                preferModelNativeSearch: initialPreferNative
            )
        )
        let initialVoiceConfig = VoiceTranscriptionConfigBox.load(from: userDefaults)
        self.voiceTranscriptionConfig = initialVoiceConfig
        self.voiceTranscriptionConfigBox = VoiceTranscriptionConfigBox(initialVoiceConfig)
        self.ollamaTagsSession = ollamaTagsSession ?? URLSession(
            configuration: LocalDiscoveryService.makeProbeSessionConfiguration(timeoutInterval: 5.0)
        )
        self.nowMsProvider = nowMsProvider
        self.presets = core.listPresets()
        self.signingMode = signingStatusProvider.currentSigningMode()

        self.httpClient = httpClient ?? LlmHttpClient(
            snapshotProvider: { [activeSnapshotBox] in
                activeSnapshotBox.current()
            },
            secretStore: secretStore,
            core: core
        )

        let directory = profilesDirectoryURL ?? FileSecretStore.defaultBaseDirectory()
        self.profilesFileURL = directory.appendingPathComponent("model_profiles.json", isDirectory: false)

        loadOrMigrateSynchronously()
        syncAllReadinessAndSnapshot()
    }

    // MARK: - Computed Properties

    public var activeProfile: ModelProfile? {
        guard let activeProfileId else { return nil }
        return profiles.first(where: { $0.id == activeProfileId })
    }

    public var activeReadiness: ReadinessState {
        guard let activeProfileId else { return .unconfigured }
        return readinessByProfileId[activeProfileId] ?? .unconfigured
    }

    public var officialPresets: [ProviderPresetInfo] {
        presets.filter { $0.layer == .officialPreset }
    }

    public func preset(for providerId: String) -> ProviderPresetInfo? {
        presets.first(where: { $0.providerId == providerId })
    }

    // MARK: - On-Device Web Search Settings

    public func loadWebSearchApiKey(for provider: WebSearchProviderKind) -> String? {
        guard let account = provider.secretAccount else { return nil }
        let stored = (try? secretStore.loadSecret(for: account))?.trimmingCharacters(in: .whitespacesAndNewlines)
        return (stored?.isEmpty == false) ? stored : nil
    }

    public func saveWebSearchApiKey(_ rawKey: String, for provider: WebSearchProviderKind) throws {
        guard let account = provider.secretAccount else { return }
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            try secretStore.deleteSecret(for: account)
        } else {
            try secretStore.saveSecret(trimmed, for: account)
        }
    }

    public func makeWebSearchClient(session: URLSession? = nil) -> AgentWebSearchClient {
        AgentWebSearchClient(
            configProvider: { [webSearchConfigBox] in
                webSearchConfigBox.current()
            },
            secretStore: secretStore,
            session: session
        )
    }

    private func syncWebSearchConfigSnapshot() {
        webSearchConfigBox.update(
            AgentWebSearchConfigSnapshot(
                isEnabled: isWebSearchEnabled,
                provider: webSearchProvider,
                preferModelNativeSearch: preferModelNativeWebSearch
            )
        )
    }

    // MARK: - Voice Transcription Settings & Discovery

    /// Normalized Base URL of the currently active profile, used to isolate per-endpoint overrides.
    public var activeNormalizedBaseURL: String? {
        guard let active = activeProfile else { return nil }
        if let normalized = try? core.normalizeBaseURL(active.baseURL) {
            return normalized
        }
        let trimmed = active.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// Reads or updates the optional custom transcription model override for the currently active endpoint.
    public var activePreferredTranscriptionModelId: String {
        get {
            guard let endpoint = activeNormalizedBaseURL else { return "" }
            return voiceTranscriptionConfig.preferredModelId(forNormalizedBaseURL: endpoint) ?? ""
        }
        set {
            guard let endpoint = activeNormalizedBaseURL else { return }
            var updated = voiceTranscriptionConfig
            updated.setPreferredModelId(newValue, forNormalizedBaseURL: endpoint)
            voiceTranscriptionConfig = updated
        }
    }

    public func makeVoiceTranscriber(session: URLSession? = nil) -> any CloudVoiceTranscribing {
        LiveCloudVoiceTranscriber(
            snapshotProvider: { [activeSnapshotBox] in
                activeSnapshotBox.current()
            },
            configBox: voiceTranscriptionConfigBox,
            secretStore: secretStore,
            httpClient: httpClient,
            core: core,
            session: session
        )
    }

    public func refreshTranscriptionModels(session: URLSession? = nil) async {
        guard !isRefreshingTranscriptionModels else { return }
        isRefreshingTranscriptionModels = true
        transcriptionModelDiscoveryError = nil
        let identityAtStart = currentVoiceEndpointIdentity()
        defer { isRefreshingTranscriptionModels = false }

        do {
            let models = try await makeVoiceTranscriber(session: session)
                .discoverTranscriptionModels(forceRefresh: true)
            guard currentVoiceEndpointIdentity() == identityAtStart else { return }
            discoveredTranscriptionModels = models
        } catch {
            guard currentVoiceEndpointIdentity() == identityAtStart else { return }
            discoveredTranscriptionModels = []
            if let cloudErr = error as? CloudVoiceTranscriptionError {
                transcriptionModelDiscoveryError = cloudErr.localizedMessage(isEnglish: HolmKitL10n.isEnglish())
            } else {
                transcriptionModelDiscoveryError = error.localizedDescription
            }
        }
    }

    private func currentVoiceEndpointIdentity() -> String {
        guard let active = activeProfile else { return "none" }
        let normalized = (try? core.normalizeBaseURL(active.baseURL))
            ?? active.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let secret = resolveEffectiveSecret(secretAccount: active.secretAccount, apiKeyInput: nil) ?? ""
        let headerMaterial = active.sensitiveHeaderAccounts
            .sorted(by: { $0.key < $1.key })
            .compactMap { name, account -> String? in
                guard let val = loadSecret(for: account), !val.isEmpty else { return nil }
                return "\(name)=\(val)"
            }
            .joined(separator: ";")
        let fp = Self.shortFingerprint(for: "\(secret)|\(headerMaterial)")
        return "\(active.protocolFamily.rawValue)|\(normalized)|\(fp)"
    }

    // MARK: - Discovery & Bootstrap

    public func bootstrapAndDiscover() async {
        await refreshLocalDiscovery()
    }

    public func refreshLocalDiscovery() async {
        guard !isDiscovering else { return }
        isDiscovering = true
        defer {
            isDiscovering = false
            syncAllReadinessAndSnapshot()
        }

        let finalSnapshot = await discoveryService.discoverProgressively { [weak self] partial in
            await MainActor.run {
                self?.applyDiscoverySnapshot(partial)
            }
        }
        applyDiscoverySnapshot(finalSnapshot)
    }

    /// One-click reconnect for the active profile: refreshes loopback discovery first, and if the active
    /// profile is still not `.ready` (or is a non-local profile), forces a live model refresh and connection probe.
    public func reconnectActiveProfile() async {
        await refreshLocalDiscovery()
        guard let active = activeProfile else { return }
        if !activeReadiness.isReady || !active.isLocalProvider {
            await refreshModels(for: active.id, force: true)
            if let latest = activeProfile,
               !latest.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                _ = await testConnection(profileId: latest.id)
            }
            syncAllReadinessAndSnapshot()
        }
    }

    private func applyDiscoverySnapshot(_ snapshot: LocalDiscoverySnapshot) {
        discoverySnapshot = snapshot
        for service in snapshot.localServices where !service.models.isEmpty {
            seedLocalDiscoveryModelCache(for: service)
        }
        syncAllReadinessAndSnapshot()
    }

    /// Returns true if the user has already configured at least one cloud profile with a stored API key.
    public var hasAnyConfiguredCloudAPIKey: Bool {
        profiles.contains { profile in
            profile.requiresAPIKey && hasStoredSecret(for: profile.secretAccount)
        }
    }

    /// Returns true iff any saved profile has a non-empty `modelId` AND either a stored API key
    /// (for cloud providers) or is a local provider (Ollama / LM Studio / MLX / Local Gateway).
    public var hasAnyConfiguredModelProfile: Bool {
        profiles.contains { profile in
            guard !profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                return false
            }
            if profile.requiresAPIKey {
                return hasStoredSecret(for: profile.secretAccount)
            }
            return profile.isLocalProvider
        }
    }

    /// Candidate local engine & model for the zero-API-key icebreaker banner.
    /// Shown only when no cloud API key is configured, no active model is ready, and a running local
    /// engine (Ollama / LM Studio / MLX / Local Gateway) exposes at least one model.
    public var preferredLocalIcebreakerCandidate: LocalIcebreakerCandidate? {
        guard !hasAnyConfiguredCloudAPIKey else { return nil }
        if let active = activeProfile,
           !active.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           activeReadiness.isReady {
            return nil
        }
        let priority = ["ollama", "lm_studio", "mlx", "local_gateway"]
        let candidates = discoverySnapshot.localServices
            .filter { !$0.models.isEmpty }
            .sorted { lhs, rhs in
                let li = priority.firstIndex(of: lhs.providerId) ?? 99
                let ri = priority.firstIndex(of: rhs.providerId) ?? 99
                return li < ri
            }
        guard let best = candidates.first,
              let firstModel = best.models.first else {
            return nil
        }
        let cleanName = core.cleanModelName(rawId: firstModel.rawId, displayHint: firstModel.displayHint).displayName
        return LocalIcebreakerCandidate(
            service: best,
            modelId: firstModel.rawId,
            modelDisplayName: cleanName
        )
    }

    /// One-click enablement for the zero-API-key local icebreaker banner.
    @discardableResult
    public func enableLocalIcebreaker(_ candidate: LocalIcebreakerCandidate) throws -> ModelProfile {
        try importLocalServiceAsProfile(candidate.service, preferredModelId: candidate.modelId)
    }

    // MARK: - Profile Selection & Hot Switching

    public func switchActiveProfile(id: String) {
        guard profiles.contains(where: { $0.id == id }) else { return }
        activeProfileId = id
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
    }

    public func switchActiveModel(modelId: String) {
        guard let activeId = activeProfileId,
              let idx = profiles.firstIndex(where: { $0.id == activeId }) else {
            return
        }
        let trimmed = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        profiles[idx].modelId = trimmed
        profiles[idx].lastVerifiedLatencyMs = nil
        profiles[idx].lastVerifiedAtMs = nil
        // Always clear State 3 manual override when switching models (Design v2 §3.4.1).
        profiles[idx].manualReasoningEffortOverride = nil

        // Forced stale validation: if cached capability for the new model does not support the stored
        // reasoning effort (or omits reasoning metadata), automatically reset to `nil` (provider default).
        if let stored = profiles[idx].reasoningEffortByModel[trimmed] {
            let cap = reasoningCapability(
                providerId: profiles[idx].providerId,
                baseURL: profiles[idx].baseURL,
                secretAccount: profiles[idx].secretAccount,
                apiKeyInput: nil,
                modelId: trimmed
            )
            let hasCatalog = hasFetchedModelCatalog(
                providerId: profiles[idx].providerId,
                baseURL: profiles[idx].baseURL,
                secretAccount: profiles[idx].secretAccount,
                apiKeyInput: nil
            )
            if let cap {
                if !cap.isValidSelection(stored) {
                    profiles[idx].reasoningEffortByModel.removeValue(forKey: trimmed)
                }
            } else if hasCatalog {
                profiles[idx].reasoningEffortByModel.removeValue(forKey: trimmed)
            }
        }

        lastErrorByProfileId.removeValue(forKey: activeId)
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
    }

    // MARK: - Vendor Dynamic Reasoning Capability & Per-Model Selection (Pillar B)

    public func hasFetchedModelCatalog(
        providerId: String,
        baseURL: String,
        secretAccount: String?,
        apiKeyInput: String?
    ) -> Bool {
        let key = cacheKey(
            providerId: providerId,
            baseURL: baseURL,
            secretAccount: secretAccount,
            apiKeyInput: apiKeyInput
        )
        if modelsByCacheKey[key] != nil {
            return true
        }
        if providerId == "local_gateway" || providerId == "ollama" || providerId == "lm_studio" || providerId == "mlx" {
            return localDiscoveryModels(for: providerId, baseURL: baseURL) != nil
        }
        return false
    }

    public func reasoningCapability(for profile: ModelProfile) -> ModelReasoningCapability? {
        reasoningCapability(
            providerId: profile.providerId,
            baseURL: profile.baseURL,
            secretAccount: profile.secretAccount,
            apiKeyInput: nil,
            modelId: profile.modelId
        )
    }

    public func reasoningCapability(
        providerId: String,
        baseURL: String,
        secretAccount: String?,
        apiKeyInput: String?,
        modelId: String
    ) -> ModelReasoningCapability? {
        let trimmed = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let key = cacheKey(
            providerId: providerId,
            baseURL: baseURL,
            secretAccount: secretAccount,
            apiKeyInput: apiKeyInput
        )
        if let cached = modelsByCacheKey[key]?.models.first(where: { $0.rawId == trimmed }) {
            return cached.reasoningCapability
        }
        if let local = localDiscoveryModels(for: providerId, baseURL: baseURL)?
            .first(where: { $0.rawId == trimmed }) {
            return local.reasoningCapability
        }
        return nil
    }

    public func reasoningState(for profile: ModelProfile) -> ReasoningCapabilitySupport {
        guard let cap = reasoningCapability(for: profile), cap.isConfigurable else {
            return .unsupportedOrOmitted
        }
        return cap.support
    }

    public func activeReasoningCapability() -> ModelReasoningCapability? {
        guard let active = activeProfile else { return nil }
        return reasoningCapability(for: active)
    }

    public func activeReasoningEffort() -> String? {
        activeSnapshotBox.current()?.reasoningEffort
    }

    public func setReasoningEffort(
        _ level: String?,
        for profileId: String,
        modelId: String? = nil
    ) {
        guard let idx = profiles.firstIndex(where: { $0.id == profileId }) else { return }
        let targetModel = (modelId ?? profiles[idx].modelId).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !targetModel.isEmpty else { return }
        let trimmed = level?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if trimmed.isEmpty {
            profiles[idx].reasoningEffortByModel.removeValue(forKey: targetModel)
        } else {
            profiles[idx].reasoningEffortByModel[targetModel] = trimmed
        }
        profiles[idx].manualReasoningEffortOverride = nil
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
    }

    public func setActiveReasoningEffort(_ level: String?) {
        guard let activeId = activeProfileId else { return }
        setReasoningEffort(level, for: activeId)
    }

    /// Resets the persisted reasoning selection back to `nil` (provider default),
    /// called automatically when a provider rejects the reasoning parameter with HTTP 400/422.
    public func resetActiveReasoningEffortToDefault(
        profileId: String? = nil,
        modelId: String? = nil
    ) {
        let targetProfileId = profileId ?? activeProfileId
        guard let targetProfileId,
              let idx = profiles.firstIndex(where: { $0.id == targetProfileId }) else {
            return
        }
        let targetModel = (modelId ?? profiles[idx].modelId).trimmingCharacters(in: .whitespacesAndNewlines)
        if !targetModel.isEmpty {
            profiles[idx].reasoningEffortByModel.removeValue(forKey: targetModel)
        }
        profiles[idx].manualReasoningEffortOverride = nil
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
    }

    /// Enriches a cached Ollama model list with `/api/show` thinking capability metadata when missing.
    public func refreshOllamaCapabilitiesIfNeeded(for profileId: String) async {
        guard let profile = profiles.first(where: { $0.id == profileId }),
              profile.providerId == "ollama" else { return }
        let key = cacheKey(
            providerId: profile.providerId,
            baseURL: profile.baseURL,
            secretAccount: profile.secretAccount,
            apiKeyInput: nil
        )
        guard let existing = modelsByCacheKey[key]?.models ?? localDiscoveryModels(for: profile.providerId, baseURL: profile.baseURL),
              !existing.isEmpty else {
            return
        }
        let enriched = await enrichOllamaModelsWithShowCapabilities(existing, baseURL: profile.baseURL)
        modelsByCacheKey[key] = CachedModelList(
            cacheKey: key,
            models: enriched,
            fetchedAtMs: nowMsProvider()
        )
        reconcileStoredReasoningEfforts(forCacheKey: key)
        syncAllReadinessAndSnapshot()
    }

    // MARK: - Profile CRUD & Header Isolation

    @discardableResult
    public func upsertProfile(
        _ draft: ModelProfileDraft,
        apiKeyInput: String? = nil,
        sensitiveHeaderValues: [String: String] = [:]
    ) throws -> ModelProfile {
        let profileId = draft.id ?? UUID().uuidString
        let existingIndex = profiles.firstIndex(where: { $0.id == profileId })
        let existingProfile = existingIndex.map { profiles[$0] }

        let trimmedURL = draft.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedBaseURL = (try? core.normalizeBaseURL(trimmedURL)) ?? trimmedURL
        let trimmedModelId = draft.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedName = draft.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let finalName = trimmedName.isEmpty
            ? (preset(for: draft.providerId)?.displayName ?? "自定义配置")
            : trimmedName

        // Validate and segregate customHeaders vs sensitiveHeaderAccounts.
        var cleanCustomHeaders: [String: String] = [:]
        var promotedSensitiveValues: [String: String] = [:]

        for (rawName, value) in draft.customHeaders {
            try LlmHttpClient.validateCustomHeader(name: rawName, value: value)
            let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
            if Self.isSensitiveHeaderName(name) {
                promotedSensitiveValues[name] = value
            } else {
                cleanCustomHeaders[name] = value
            }
        }

        for (rawName, value) in sensitiveHeaderValues {
            let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
            if !value.isEmpty {
                try LlmHttpClient.validateCustomHeader(name: name, value: value)
            } else if name.isEmpty {
                try LlmHttpClient.validateCustomHeader(name: rawName, value: value)
            }
            promotedSensitiveValues[name] = value
            cleanCustomHeaders.removeValue(forKey: name)
        }

        var nextSensitiveAccounts = draft.sensitiveHeaderAccounts
        for (name, value) in promotedSensitiveValues {
            if value.isEmpty {
                if let oldAccount = nextSensitiveAccounts.removeValue(forKey: name) {
                    deleteSecretIfUnreferenced(oldAccount, excludingProfileId: profileId)
                }
            } else {
                let account = nextSensitiveAccounts[name]
                    ?? "holm.profile.\(profileId).header.\(Self.headerAccountSlug(name))"
                try secretStore.saveSecret(value, for: account)
                nextSensitiveAccounts[name] = account
            }
        }

        // Remove any sensitive header accounts that were dropped from the draft.
        if let existingProfile {
            for (oldName, oldAccount) in existingProfile.sensitiveHeaderAccounts
            where nextSensitiveAccounts[oldName] == nil {
                deleteSecretIfUnreferenced(oldAccount, excludingProfileId: profileId)
            }
        }

        // Determine secretAccount and whether the API key actually changed.
        var resolvedSecretAccount = (draft.secretAccount ?? existingProfile?.secretAccount ?? "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if draft.requiresAPIKey && resolvedSecretAccount.isEmpty {
            resolvedSecretAccount = "holm.profile.\(profileId)"
        }

        var keyDidChange = false
        if let apiKeyInput {
            let trimmedKey = apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines)
            let previousSecret = resolvedSecretAccount.isEmpty
                ? nil
                : (try? secretStore.loadSecret(for: resolvedSecretAccount))?.trimmingCharacters(in: .whitespacesAndNewlines)

            if trimmedKey.isEmpty {
                if previousSecret != nil {
                    keyDidChange = true
                    deleteSecretIfUnreferenced(resolvedSecretAccount, excludingProfileId: profileId)
                }
            } else {
                if resolvedSecretAccount.isEmpty {
                    resolvedSecretAccount = "holm.profile.\(profileId)"
                }
                if previousSecret != trimmedKey {
                    keyDidChange = true
                }
                try secretStore.saveSecret(trimmedKey, for: resolvedSecretAccount)
            }
        }

        let connectionFieldsChanged: Bool
        if let existingProfile {
            connectionFieldsChanged = keyDidChange
                || existingProfile.providerId != draft.providerId
                || existingProfile.protocolFamily != draft.protocolFamily
                || existingProfile.baseURL != resolvedBaseURL
                || existingProfile.modelId != trimmedModelId
                || existingProfile.requiresAPIKey != draft.requiresAPIKey
                || existingProfile.customHeaders != cleanCustomHeaders
                || existingProfile.sensitiveHeaderAccounts != nextSensitiveAccounts
                || !promotedSensitiveValues.isEmpty
        } else {
            connectionFieldsChanged = true
        }

        let nextLatency: Int? = connectionFieldsChanged ? nil : existingProfile?.lastVerifiedLatencyMs
        let nextVerifiedAt: Int64? = connectionFieldsChanged ? nil : existingProfile?.lastVerifiedAtMs

        var nextReasoningMap = draft.reasoningEffortByModel
        let modelChanged = existingProfile != nil && existingProfile?.modelId != trimmedModelId
        let trimmedManual = draft.manualReasoningEffortOverride?.trimmingCharacters(in: .whitespacesAndNewlines)
        let nextManualOverride: String? = modelChanged
            ? nil
            : ((trimmedManual?.isEmpty == false) ? trimmedManual : nil)

        if !trimmedModelId.isEmpty,
           let stored = nextReasoningMap[trimmedModelId] {
            let cap = reasoningCapability(
                providerId: draft.providerId,
                baseURL: resolvedBaseURL,
                secretAccount: resolvedSecretAccount,
                apiKeyInput: apiKeyInput,
                modelId: trimmedModelId
            )
            let hasCatalog = hasFetchedModelCatalog(
                providerId: draft.providerId,
                baseURL: resolvedBaseURL,
                secretAccount: resolvedSecretAccount,
                apiKeyInput: apiKeyInput
            )
            if let cap {
                if !cap.isValidSelection(stored) {
                    nextReasoningMap.removeValue(forKey: trimmedModelId)
                }
            } else if hasCatalog {
                nextReasoningMap.removeValue(forKey: trimmedModelId)
            }
        }

        let saved = ModelProfile(
            id: profileId,
            name: finalName,
            providerId: draft.providerId,
            protocolFamily: draft.protocolFamily,
            baseURL: resolvedBaseURL,
            modelId: trimmedModelId,
            requiresAPIKey: draft.requiresAPIKey,
            secretAccount: resolvedSecretAccount,
            sourceKind: draft.sourceKind,
            temperature: draft.temperature,
            customHeaders: cleanCustomHeaders,
            sensitiveHeaderAccounts: nextSensitiveAccounts,
            lastVerifiedLatencyMs: nextLatency,
            lastVerifiedAtMs: nextVerifiedAt,
            reasoningEffortByModel: nextReasoningMap,
            manualReasoningEffortOverride: nextManualOverride
        )

        if let existingIndex {
            profiles[existingIndex] = saved
        } else {
            profiles.append(saved)
        }

        if connectionFieldsChanged {
            lastErrorByProfileId.removeValue(forKey: saved.id)
        }

        activeProfileId = saved.id
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
        return saved
    }

    public func deleteProfile(id: String) throws {
        guard let index = profiles.firstIndex(where: { $0.id == id }) else {
            return
        }
        let removed = profiles.remove(at: index)
        lastErrorByProfileId.removeValue(forKey: id)

        if activeProfileId == id {
            activeProfileId = nil
        }

        persistProfilesDocument()
        syncAllReadinessAndSnapshot()

        var candidateAccounts: [String] = []
        if !removed.secretAccount.isEmpty {
            candidateAccounts.append(removed.secretAccount)
        }
        candidateAccounts.append(contentsOf: removed.sensitiveHeaderAccounts.values)

        for account in Set(candidateAccounts) {
            if !isSecretAccountReferenced(account) {
                try secretStore.deleteSecret(for: account)
            }
        }
    }

    // MARK: - Layer 1 One-Click Imports

    @discardableResult
    public func importEnvDiscoveryAsProfile(_ item: EnvKeyDiscovery) throws -> ModelProfile {
        let presetSpec = preset(for: item.providerId)
        let rawSecret = discoveryService.readEnvSecret(for: item.envVarName)?
            .trimmingCharacters(in: .whitespacesAndNewlines)

        if let existingIndex = profiles.firstIndex(where: {
            $0.sourceKind == .importedFromEnv(envVarName: item.envVarName)
        }) {
            var existing = profiles[existingIndex]
            let account = existing.secretAccount.isEmpty
                ? "holm.profile.\(existing.id)"
                : existing.secretAccount
            existing.secretAccount = account
            if let rawSecret, !rawSecret.isEmpty {
                let previous = try? secretStore.loadSecret(for: account)
                try secretStore.saveSecret(rawSecret, for: account)
                if previous != rawSecret {
                    existing.lastVerifiedLatencyMs = nil
                    existing.lastVerifiedAtMs = nil
                    lastErrorByProfileId.removeValue(forKey: existing.id)
                }
            }
            profiles[existingIndex] = existing
            activeProfileId = existing.id
            persistProfilesDocument()
            syncAllReadinessAndSnapshot()
            return existing
        }

        let newId = UUID().uuidString
        let secretAccount = "holm.profile.\(newId)"
        if let rawSecret, !rawSecret.isEmpty {
            try secretStore.saveSecret(rawSecret, for: secretAccount)
        }

        let baseURL = presetSpec?.defaultBaseURL ?? item.defaultBaseURL
        let normalizedBaseURL = (try? core.normalizeBaseURL(baseURL)) ?? baseURL

        let profile = ModelProfile(
            id: newId,
            name: "\(item.displayName) (Env)",
            providerId: item.providerId,
            protocolFamily: presetSpec?.protocolFamily ?? item.protocolFamily,
            baseURL: normalizedBaseURL,
            modelId: "",
            requiresAPIKey: true,
            secretAccount: secretAccount,
            sourceKind: .importedFromEnv(envVarName: item.envVarName),
            temperature: 0.2
        )

        profiles.append(profile)
        activeProfileId = profile.id
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
        return profile
    }

    @discardableResult
    public func importLocalServiceAsProfile(
        _ item: LocalServiceDiscovery,
        preferredModelId: String? = nil
    ) throws -> ModelProfile {
        // Ensure directly-passed discoveries (e.g. from unit tests) are tracked in discoverySnapshot.
        var services = discoverySnapshot.localServices
        if let idx = services.firstIndex(where: { $0.providerId == item.providerId }) {
            services[idx] = item
        } else {
            services.append(item)
        }
        let timestamp = discoverySnapshot.discoveredAtMs > 0
            ? discoverySnapshot.discoveredAtMs
            : nowMsProvider()
        discoverySnapshot = LocalDiscoverySnapshot(
            envKeys: discoverySnapshot.envKeys,
            localServices: services,
            discoveredAtMs: timestamp
        )

        let chosenModel: String
        if let preferred = preferredModelId?.trimmingCharacters(in: .whitespacesAndNewlines),
           !preferred.isEmpty {
            chosenModel = preferred
        } else {
            chosenModel = ""
        }

        let normalizedBaseURL = (try? core.normalizeBaseURL(item.baseURL)) ?? item.baseURL

        if let existingIdx = profiles.firstIndex(where: { profile in
            areEquivalentLocalEndpoints(profile.baseURL, normalizedBaseURL)
                || (profile.providerId == item.providerId && profile.isLocalProvider)
        }) {
            var existing = profiles[existingIdx]
            let targetModel = chosenModel.isEmpty ? existing.modelId : chosenModel
            if existing.modelId != targetModel || existing.baseURL != normalizedBaseURL {
                existing.modelId = targetModel
                existing.baseURL = normalizedBaseURL
                existing.lastVerifiedLatencyMs = nil
                existing.lastVerifiedAtMs = nil
                lastErrorByProfileId.removeValue(forKey: existing.id)
            }
            if !item.models.isEmpty {
                seedLocalDiscoveryModelCache(for: item)
            }
            profiles[existingIdx] = existing
            activeProfileId = existing.id
            persistProfilesDocument()
            syncAllReadinessAndSnapshot()
            return existing
        }

        let profile = ModelProfile(
            id: UUID().uuidString,
            name: item.displayName,
            providerId: item.providerId,
            protocolFamily: item.protocolFamily,
            baseURL: normalizedBaseURL,
            modelId: chosenModel,
            requiresAPIKey: false,
            secretAccount: "",
            sourceKind: .localDiscovered,
            temperature: 0.2
        )

        if !item.models.isEmpty {
            seedLocalDiscoveryModelCache(for: item)
        }

        profiles.append(profile)
        activeProfileId = profile.id
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
        return profile
    }

    public func existingLocalProfile(for item: LocalServiceDiscovery) -> ModelProfile? {
        profiles.first { profile in
            areEquivalentLocalEndpoints(profile.baseURL, item.baseURL)
                || (profile.providerId == item.providerId && profile.isLocalProvider)
        }
    }

    public func existingEnvProfile(for item: EnvKeyDiscovery) -> ModelProfile? {
        profiles.first { $0.sourceKind == .importedFromEnv(envVarName: item.envVarName) }
    }

    public func areEquivalentLocalEndpoints(_ lhs: String, _ rhs: String) -> Bool {
        let normLhs = (try? core.normalizeBaseURL(lhs)) ?? lhs.trimmingCharacters(in: .whitespacesAndNewlines)
        let normRhs = (try? core.normalizeBaseURL(rhs)) ?? rhs.trimmingCharacters(in: .whitespacesAndNewlines)

        guard let compL = URLComponents(string: normLhs),
              let compR = URLComponents(string: normRhs),
              let schemeL = compL.scheme?.lowercased(),
              let schemeR = compR.scheme?.lowercased(),
              schemeL == schemeR,
              let hostL = compL.host?.lowercased(),
              let hostR = compR.host?.lowercased() else {
            return normLhs.lowercased() == normRhs.lowercased()
        }

        let canonicalHost: (String) -> String = { host in
            switch host {
            case "localhost", "127.0.0.1", "::1", "[::1]":
                return "__loopback__"
            default:
                return host
            }
        }
        guard canonicalHost(hostL) == canonicalHost(hostR) else {
            return false
        }

        let defaultPort = schemeL == "https" ? 443 : 80
        let portL = compL.port ?? defaultPort
        let portR = compR.port ?? defaultPort
        guard portL == portR else {
            return false
        }

        let pathL = compL.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let pathR = compR.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        return pathL == pathR
    }

    // MARK: - Optional Legacy Keychain Import (Explicit User Action Only)

    @discardableResult
    public func importLegacyKeychainSecretIfPresent() throws -> Bool {
        let legacyKeychain = KeychainStore()
        guard let legacySecret = try legacyKeychain.loadSecret(for: OpenAICompatibleClient.defaultSecretAccount)?
            .trimmingCharacters(in: .whitespacesAndNewlines),
              !legacySecret.isEmpty else {
            return false
        }

        if let activeId = activeProfileId,
           let idx = profiles.firstIndex(where: { $0.id == activeId }),
           profiles[idx].requiresAPIKey {
            let account = profiles[idx].secretAccount.isEmpty
                ? "holm.profile.\(activeId)"
                : profiles[idx].secretAccount
            profiles[idx].secretAccount = account
            profiles[idx].lastVerifiedLatencyMs = nil
            profiles[idx].lastVerifiedAtMs = nil
            try secretStore.saveSecret(legacySecret, for: account)
            lastErrorByProfileId.removeValue(forKey: activeId)
            persistProfilesDocument()
            syncAllReadinessAndSnapshot()
            return true
        }

        let sniff = core.sniffApiKey(legacySecret)
        let targetProviderId: String
        switch sniff.matchKind {
        case let .exact(providerId):
            targetProviderId = providerId
        default:
            targetProviderId = "openai"
        }

        let presetSpec = preset(for: targetProviderId) ?? officialPresets.first
        let profileId = UUID().uuidString
        let account = "holm.profile.\(profileId)"
        try secretStore.saveSecret(legacySecret, for: account)

        let profile = ModelProfile(
            id: profileId,
            name: "导入的旧版配置",
            providerId: presetSpec?.providerId ?? targetProviderId,
            protocolFamily: presetSpec?.protocolFamily ?? .openAICompatible,
            baseURL: presetSpec?.defaultBaseURL ?? "https://api.openai.com/v1",
            modelId: "",
            requiresAPIKey: true,
            secretAccount: account,
            sourceKind: .migratedLegacy
        )
        profiles.append(profile)
        activeProfileId = profile.id
        persistProfilesDocument()
        syncAllReadinessAndSnapshot()
        return true
    }

    // MARK: - Connection Probe

    @discardableResult
    public func testConnection(profileId: String) async -> ConnectionProbeResult {
        guard let idx = profiles.firstIndex(where: { $0.id == profileId }) else {
            return ConnectionProbeResult(
                isSuccess: false,
                latencyMs: nil,
                error: LlmMappedError(
                    category: .modelOrEndpointNotFound,
                    title: "未找到配置",
                    message: "目标 Profile 不存在。",
                    actionableHint: "请刷新或重新选择配置。",
                    retryable: false
                )
            )
        }

        let profile = profiles[idx]
        readinessByProfileId[profileId] = .probing

        let result = await httpClient.probeConnection(
            protocolFamily: profile.protocolFamily,
            baseURL: profile.baseURL,
            modelId: profile.modelId,
            requiresAPIKey: profile.requiresAPIKey,
            secretAccount: profile.secretAccount,
            apiKeyOverride: nil,
            customHeaders: profile.customHeaders,
            sensitiveHeaderAccounts: profile.sensitiveHeaderAccounts,
            providerId: profile.providerId
        )

        guard let updatedIdx = profiles.firstIndex(where: { $0.id == profileId }) else {
            return result
        }

        if result.isSuccess {
            profiles[updatedIdx].lastVerifiedLatencyMs = result.latencyMs
            profiles[updatedIdx].lastVerifiedAtMs = nowMsProvider()
            lastErrorByProfileId.removeValue(forKey: profileId)
            recordLocalServiceOnline(
                providerId: profiles[updatedIdx].providerId,
                protocolFamily: profiles[updatedIdx].protocolFamily,
                baseURL: profiles[updatedIdx].baseURL,
                models: nil,
                latencyMs: result.latencyMs
            )
            persistProfilesDocument()
            syncAllReadinessAndSnapshot()
        } else {
            profiles[updatedIdx].lastVerifiedLatencyMs = nil
            profiles[updatedIdx].lastVerifiedAtMs = nil
            if let err = result.error {
                lastErrorByProfileId[profileId] = err
            }
            if Self.isLocalUnreachableError(result.error) {
                _ = removeStaleLocalServiceIfPresent(baseURL: profiles[updatedIdx].baseURL)
            }
            persistProfilesDocument()
            syncAllReadinessAndSnapshot()
        }

        return result
    }

    @discardableResult
    public func testDraftConnection(
        _ draft: ModelProfileDraft,
        apiKeyInput: String?,
        sensitiveHeaderValues: [String: String] = [:]
    ) async -> ConnectionProbeResult {
        let matchedProfileIdOnStart: String? = if let draftId = draft.id,
           let saved = profiles.first(where: { $0.id == draftId }),
           doesDraftMatchSavedProfile(
               draft,
               saved: saved,
               apiKeyInput: apiKeyInput,
               sensitiveHeaderValues: sensitiveHeaderValues
           ) {
            draftId
        } else {
            nil
        }

        if let matchedProfileIdOnStart {
            readinessByProfileId[matchedProfileIdOnStart] = .probing
        }

        // Validate temporary sensitive headers before running probe if provided.
        var tempCustomHeaders = draft.customHeaders
        var tempSensitiveAccounts = draft.sensitiveHeaderAccounts

        for (rawName, value) in sensitiveHeaderValues {
            let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
            if value.isEmpty {
                tempSensitiveAccounts.removeValue(forKey: name)
            } else {
                // For draft probe before saving, pass non-empty override headers temporarily after validation.
                do {
                    try LlmHttpClient.validateCustomHeader(name: name, value: value)
                    let tempAccount = "holm.draft.header.\(UUID().uuidString)"
                    try secretStore.saveSecret(value, for: tempAccount)
                    tempSensitiveAccounts[name] = tempAccount
                    tempCustomHeaders.removeValue(forKey: name)
                } catch let hubError as LlmHubError {
                    if let matchedProfileIdOnStart {
                        lastErrorByProfileId[matchedProfileIdOnStart] = hubError.mapped
                        syncAllReadinessAndSnapshot()
                    }
                    return ConnectionProbeResult(isSuccess: false, latencyMs: nil, error: hubError.mapped)
                } catch {
                    // Ignore secret store error in fallback
                }
            }
        }

        defer {
            for (name, account) in tempSensitiveAccounts
            where draft.sensitiveHeaderAccounts[name] != account {
                try? secretStore.deleteSecret(for: account)
            }
        }

        let result = await httpClient.probeConnection(
            protocolFamily: draft.protocolFamily,
            baseURL: draft.baseURL,
            modelId: draft.modelId,
            requiresAPIKey: draft.requiresAPIKey,
            secretAccount: draft.secretAccount,
            apiKeyOverride: apiKeyInput,
            customHeaders: tempCustomHeaders,
            sensitiveHeaderAccounts: tempSensitiveAccounts,
            providerId: draft.providerId
        )

        var didUpdateLocalDiscovery = false
        if result.isSuccess {
            didUpdateLocalDiscovery = recordLocalServiceOnline(
                providerId: draft.providerId,
                protocolFamily: draft.protocolFamily,
                baseURL: draft.baseURL,
                models: nil,
                latencyMs: result.latencyMs
            )
        } else if Self.isLocalUnreachableError(result.error) {
            didUpdateLocalDiscovery = removeStaleLocalServiceIfPresent(baseURL: draft.baseURL)
        }

        if let draftId = draft.id,
           let idx = profiles.firstIndex(where: { $0.id == draftId }),
           doesDraftMatchSavedProfile(
               draft,
               saved: profiles[idx],
               apiKeyInput: apiKeyInput,
               sensitiveHeaderValues: sensitiveHeaderValues
           ) {
            if result.isSuccess {
                profiles[idx].lastVerifiedLatencyMs = result.latencyMs
                profiles[idx].lastVerifiedAtMs = nowMsProvider()
                lastErrorByProfileId.removeValue(forKey: draftId)
            } else {
                profiles[idx].lastVerifiedLatencyMs = nil
                profiles[idx].lastVerifiedAtMs = nil
                if let err = result.error {
                    lastErrorByProfileId[draftId] = err
                }
            }
            persistProfilesDocument()
            syncAllReadinessAndSnapshot()
        } else if didUpdateLocalDiscovery {
            syncAllReadinessAndSnapshot()
        }

        return result
    }

    private func doesDraftMatchSavedProfile(
        _ draft: ModelProfileDraft,
        saved: ModelProfile,
        apiKeyInput: String?,
        sensitiveHeaderValues: [String: String]
    ) -> Bool {
        guard saved.providerId == draft.providerId,
              saved.protocolFamily == draft.protocolFamily,
              saved.requiresAPIKey == draft.requiresAPIKey,
              saved.modelId == draft.modelId.trimmingCharacters(in: .whitespacesAndNewlines),
              saved.customHeaders == draft.customHeaders,
              saved.sensitiveHeaderAccounts == draft.sensitiveHeaderAccounts else {
            return false
        }

        let normalizedSavedURL = (try? core.normalizeBaseURL(saved.baseURL))
            ?? saved.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalizedDraftURL = (try? core.normalizeBaseURL(draft.baseURL))
            ?? draft.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard normalizedSavedURL == normalizedDraftURL else {
            return false
        }

        if let draftAccount = draft.secretAccount?.trimmingCharacters(in: .whitespacesAndNewlines),
           draftAccount != saved.secretAccount {
            return false
        }

        if let apiKeyInput {
            let trimmedInput = apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines)
            let savedSecret = (saved.secretAccount.isEmpty ? nil : loadSecret(for: saved.secretAccount))?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard trimmedInput == savedSecret else {
                return false
            }
        }

        for (rawName, value) in sensitiveHeaderValues {
            let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
            if value.isEmpty {
                if saved.sensitiveHeaderAccounts[name] != nil {
                    return false
                }
            } else {
                guard let account = saved.sensitiveHeaderAccounts[name],
                      loadSecret(for: account) == value else {
                    return false
                }
            }
        }

        return true
    }

    // MARK: - Model List Fetching & 5-Minute Caching

    public func refreshModels(for profileId: String, force: Bool = false) async {
        guard let profile = profiles.first(where: { $0.id == profileId }) else { return }
        await refreshDraftModels(
            providerId: profile.providerId,
            protocolFamily: profile.protocolFamily,
            baseURL: profile.baseURL,
            requiresAPIKey: profile.requiresAPIKey,
            secretAccount: profile.secretAccount,
            apiKeyInput: nil,
            customHeaders: profile.customHeaders,
            sensitiveHeaderAccounts: profile.sensitiveHeaderAccounts,
            force: force
        )
    }

    public func refreshDraftModels(
        providerId: String,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyInput: String?,
        customHeaders: [String: String] = [:],
        sensitiveHeaderAccounts: [String: String] = [:],
        force: Bool = false
    ) async {
        let key = cacheKey(
            providerId: providerId,
            baseURL: baseURL,
            secretAccount: secretAccount,
            apiKeyInput: apiKeyInput
        )
        let nowMs = nowMsProvider()

        if !force,
           let cached = modelsByCacheKey[key],
           !cached.isExpired(nowMs: nowMs),
           !isLocalTargetCurrentlyOffline(providerId: providerId, baseURL: baseURL) {
            return
        }

        refreshingCacheKeys.insert(key)
        defer { refreshingCacheKeys.remove(key) }

        let clock = ContinuousClock()
        let fetchStart = clock.now

        do {
            let fetched: [DiscoveredModelRaw]
            if providerId == "ollama" {
                let normalized = (try? core.normalizeBaseURL(baseURL)) ?? baseURL
                let tagsBase = normalized.hasSuffix("/v1")
                    ? String(normalized.dropLast(3))
                    : normalized
                if let tagsURL = URL(string: "\(tagsBase)/api/tags") {
                    var req = URLRequest(url: tagsURL)
                    req.httpMethod = "GET"
                    req.timeoutInterval = 5
                    let (data, resp) = try await ollamaTagsSession.data(for: req)
                    if let http = resp as? HTTPURLResponse,
                       (200..<300).contains(http.statusCode),
                       let body = String(data: data, encoding: .utf8),
                       case let .success(parsed) = core.parseOllamaTagsResponse(rawBody: body) {
                        fetched = parsed
                    } else {
                        fetched = try await httpClient.fetchModels(
                            protocolFamily: protocolFamily,
                            baseURL: baseURL,
                            requiresAPIKey: requiresAPIKey,
                            secretAccount: secretAccount,
                            apiKeyOverride: apiKeyInput,
                            customHeaders: customHeaders,
                            sensitiveHeaderAccounts: sensitiveHeaderAccounts,
                            providerId: providerId
                        )
                    }
                } else {
                    fetched = []
                }
            } else {
                fetched = try await httpClient.fetchModels(
                    protocolFamily: protocolFamily,
                    baseURL: baseURL,
                    requiresAPIKey: requiresAPIKey,
                    secretAccount: secretAccount,
                    apiKeyOverride: apiKeyInput,
                    customHeaders: customHeaders,
                    sensitiveHeaderAccounts: sensitiveHeaderAccounts,
                    providerId: providerId
                )
            }

            let fetchElapsed = fetchStart.duration(to: clock.now)
            let fetchLatencyMs = max(
                1,
                Int(fetchElapsed.components.seconds) * 1000
                    + Int(fetchElapsed.components.attoseconds / 1_000_000_000_000_000)
            )

            let finalModels: [DiscoveredModelRaw]
            if providerId == "ollama" {
                finalModels = await enrichOllamaModelsWithShowCapabilities(fetched, baseURL: baseURL)
            } else {
                finalModels = fetched
            }

            modelsByCacheKey[key] = CachedModelList(
                cacheKey: key,
                models: finalModels,
                fetchedAtMs: nowMsProvider()
            )
            modelFetchErrorsByCacheKey.removeValue(forKey: key)
            reconcileStoredReasoningEfforts(forCacheKey: key)
            _ = recordLocalServiceOnline(
                providerId: providerId,
                protocolFamily: protocolFamily,
                baseURL: baseURL,
                models: finalModels,
                latencyMs: fetchLatencyMs
            )
            syncAllReadinessAndSnapshot()
        } catch let hubError as LlmHubError {
            modelFetchErrorsByCacheKey[key] = hubError.mapped
            if Self.isLocalUnreachableError(hubError.mapped),
               removeStaleLocalServiceIfPresent(baseURL: baseURL) {
                syncAllReadinessAndSnapshot()
            }
        } catch {
            let mapped = core.mapLlmError(
                protocolFamily: protocolFamily,
                httpStatus: nil,
                rawBody: "",
                transportError: TransportErrorKind.from(error: error)
            )
            modelFetchErrorsByCacheKey[key] = mapped
            if Self.isLocalUnreachableError(mapped),
               removeStaleLocalServiceIfPresent(baseURL: baseURL) {
                syncAllReadinessAndSnapshot()
            }
        }
    }

    public func cacheKey(
        providerId: String,
        baseURL: String,
        secretAccount: String?,
        apiKeyInput: String?
    ) -> String {
        let normalizedURL = (try? core.normalizeBaseURL(baseURL))
            ?? baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let secret = resolveEffectiveSecret(secretAccount: secretAccount, apiKeyInput: apiKeyInput) ?? ""
        let fingerprint = Self.shortFingerprint(for: secret)
        return "\(providerId)|\(normalizedURL)|\(fingerprint)"
    }

    public func mergedModels(
        for profile: ModelProfile,
        searchQuery: String = ""
    ) -> [MergedModelOption] {
        mergedModels(
            providerId: profile.providerId,
            baseURL: profile.baseURL,
            secretAccount: profile.secretAccount,
            apiKeyInput: nil,
            selectedModelId: profile.modelId,
            searchQuery: searchQuery
        )
    }

    public func mergedModels(
        providerId: String,
        baseURL: String,
        secretAccount: String?,
        apiKeyInput: String?,
        selectedModelId: String?,
        searchQuery: String = ""
    ) -> [MergedModelOption] {
        let key = cacheKey(
            providerId: providerId,
            baseURL: baseURL,
            secretAccount: secretAccount,
            apiKeyInput: apiKeyInput
        )
        let remoteModels: [DiscoveredModelRaw]?
        if let cached = modelsByCacheKey[key] {
            remoteModels = cached.models
        } else if providerId == "local_gateway" || providerId == "ollama" || providerId == "lm_studio" || providerId == "mlx" {
            remoteModels = localDiscoveryModels(for: providerId, baseURL: baseURL)
        } else {
            remoteModels = nil
        }

        return core.mergeAndFilterModels(
            providerId: providerId,
            remoteModels: remoteModels,
            selectedModelId: selectedModelId,
            searchQuery: searchQuery
        )
    }

    public func isRefreshingModels(
        providerId: String,
        baseURL: String,
        secretAccount: String?,
        apiKeyInput: String?
    ) -> Bool {
        let key = cacheKey(
            providerId: providerId,
            baseURL: baseURL,
            secretAccount: secretAccount,
            apiKeyInput: apiKeyInput
        )
        return refreshingCacheKeys.contains(key)
    }

    public func modelFetchError(
        providerId: String,
        baseURL: String,
        secretAccount: String?,
        apiKeyInput: String?
    ) -> LlmMappedError? {
        let key = cacheKey(
            providerId: providerId,
            baseURL: baseURL,
            secretAccount: secretAccount,
            apiKeyInput: apiKeyInput
        )
        return modelFetchErrorsByCacheKey[key]
    }

    public func displayModelName(for profile: ModelProfile) -> String {
        let trimmed = profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return "未指定模型"
        }
        if let curated = preset(for: profile.providerId)?.curatedModels.first(where: { $0.rawId == trimmed }) {
            return curated.displayName
        }
        let key = cacheKey(
            providerId: profile.providerId,
            baseURL: profile.baseURL,
            secretAccount: profile.secretAccount,
            apiKeyInput: nil
        )
        let cachedHint = modelsByCacheKey[key]?.models.first(where: { $0.rawId == trimmed })?.displayHint
            ?? localDiscoveryModels(for: profile.providerId, baseURL: profile.baseURL)?
                .first(where: { $0.rawId == trimmed })?.displayHint
        return core.cleanModelName(rawId: trimmed, displayHint: cachedHint).displayName
    }

    public func loadSecret(for account: String) -> String? {
        guard !account.isEmpty else { return nil }
        return try? secretStore.loadSecret(for: account)
    }

    public func hasStoredSecret(for account: String) -> Bool {
        guard let value = loadSecret(for: account)?.trimmingCharacters(in: .whitespacesAndNewlines) else {
            return false
        }
        return !value.isEmpty
    }

    // MARK: - Readiness Evaluation

    public func evaluateReadiness(
        for profile: ModelProfile,
        isMacOS: Bool = ModelHubStore.isMacOSPlatform
    ) -> ReadinessState {
        guard let normalizedURL = try? core.normalizeBaseURL(profile.baseURL) else {
            return .unconfigured
        }

        if profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .unconfigured
        }

        if profile.requiresAPIKey {
            guard hasStoredSecret(for: profile.secretAccount) else {
                return .unconfigured
            }
        }

        if Self.requiresLocalDiscoveryLiveness(
            isLocalProvider: profile.isLocalProvider,
            normalizedBaseURL: normalizedURL,
            isMacOS: isMacOS
        ) {
            let matchingService = discoverySnapshot.localServices.first { service in
                service.providerId == profile.providerId
                    || areEquivalentLocalEndpoints(service.baseURL, normalizedURL)
            }
            if matchingService == nil {
                return .offline
            }
        }

        if let error = lastErrorByProfileId[profile.id] {
            return .error(error)
        }

        return .ready(latencyMs: profile.lastVerifiedLatencyMs)
    }

    // MARK: - Local Service Liveness Reconciliation

    private static func isLocalUnreachableError(_ error: LlmMappedError?) -> Bool {
        guard let category = error?.category else { return false }
        return category == .networkUnreachable || category == .timeout
    }

    private func isLocalTargetCurrentlyOffline(providerId: String, baseURL: String) -> Bool {
        let normalized = (try? core.normalizeBaseURL(baseURL))
            ?? baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard Self.requiresLocalDiscoveryLiveness(
            isLocalProvider: Self.isLocalProviderId(providerId),
            normalizedBaseURL: normalized
        ) else {
            return false
        }
        return !discoverySnapshot.localServices.contains { service in
            service.providerId == providerId || areEquivalentLocalEndpoints(service.baseURL, normalized)
        }
    }

    @discardableResult
    private func recordLocalServiceOnline(
        providerId: String,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        models: [DiscoveredModelRaw]?,
        latencyMs: Int?
    ) -> Bool {
        let normalizedBaseURL = (try? core.normalizeBaseURL(baseURL))
            ?? baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let url = URL(string: normalizedBaseURL),
              LocalDiscoveryService.isLoopbackURL(url) else {
            return false
        }

        let resolvedProviderId: String
        if Self.isLocalProviderId(providerId) {
            resolvedProviderId = providerId
        } else if let existing = discoverySnapshot.localServices.first(where: {
            areEquivalentLocalEndpoints($0.baseURL, normalizedBaseURL)
        }) {
            resolvedProviderId = existing.providerId
        } else if let savedLocal = profiles.first(where: {
            $0.isLocalProvider && areEquivalentLocalEndpoints($0.baseURL, normalizedBaseURL)
        }) {
            resolvedProviderId = savedLocal.providerId
        } else if LlmHttpClient.isDefaultLocalGatewayEndpoint(normalizedBaseURL) {
            resolvedProviderId = "local_gateway"
        } else {
            return false
        }

        var services = discoverySnapshot.localServices
        let existingIdx = services.firstIndex { service in
            service.providerId == resolvedProviderId
                || areEquivalentLocalEndpoints(service.baseURL, normalizedBaseURL)
        }
        let existing = existingIdx.map { services[$0] }

        let cachedModelsForEndpoint: [DiscoveredModelRaw] = {
            let emptySecretKey = cacheKey(
                providerId: resolvedProviderId,
                baseURL: normalizedBaseURL,
                secretAccount: "",
                apiKeyInput: nil
            )
            if let cached = modelsByCacheKey[emptySecretKey]?.models, !cached.isEmpty {
                return cached
            }
            if let matchingProfile = profiles.first(where: {
                $0.providerId == resolvedProviderId || areEquivalentLocalEndpoints($0.baseURL, normalizedBaseURL)
            }) {
                let profileKey = cacheKey(
                    providerId: matchingProfile.providerId,
                    baseURL: matchingProfile.baseURL,
                    secretAccount: matchingProfile.secretAccount,
                    apiKeyInput: nil
                )
                if let cached = modelsByCacheKey[profileKey]?.models, !cached.isEmpty {
                    return cached
                }
            }
            return []
        }()

        let effectiveModels: [DiscoveredModelRaw]
        if let models {
            effectiveModels = models
        } else if let existingModels = existing?.models, !existingModels.isEmpty {
            effectiveModels = existingModels
        } else {
            effectiveModels = cachedModelsForEndpoint
        }

        let updatedService = LocalServiceDiscovery(
            providerId: resolvedProviderId,
            displayName: existing?.displayName
                ?? preset(for: resolvedProviderId)?.displayName
                ?? resolvedProviderId,
            protocolFamily: protocolFamily,
            baseURL: normalizedBaseURL,
            models: effectiveModels,
            latencyMs: max(1, latencyMs ?? existing?.latencyMs ?? 1)
        )

        if let existingIdx {
            services[existingIdx] = updatedService
        } else {
            services.append(updatedService)
        }
        services.sort {
            (LocalDiscoveryService.localServiceOrder[$0.providerId] ?? 99)
                < (LocalDiscoveryService.localServiceOrder[$1.providerId] ?? 99)
        }

        discoverySnapshot = LocalDiscoverySnapshot(
            envKeys: discoverySnapshot.envKeys,
            localServices: services,
            discoveredAtMs: max(1, nowMsProvider())
        )

        if !effectiveModels.isEmpty {
            seedLocalDiscoveryModelCache(for: updatedService)
        }

        for profile in profiles
        where profile.isLocalProvider
            && (profile.providerId == resolvedProviderId
                || areEquivalentLocalEndpoints(profile.baseURL, normalizedBaseURL)) {
            lastErrorByProfileId.removeValue(forKey: profile.id)
        }

        return true
    }

    @discardableResult
    private func removeStaleLocalServiceIfPresent(baseURL: String) -> Bool {
        let normalizedBaseURL = (try? core.normalizeBaseURL(baseURL))
            ?? baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let url = URL(string: normalizedBaseURL),
              LocalDiscoveryService.isLoopbackURL(url) else {
            return false
        }

        let filtered = discoverySnapshot.localServices.filter { service in
            !areEquivalentLocalEndpoints(service.baseURL, normalizedBaseURL)
        }
        guard filtered.count != discoverySnapshot.localServices.count else {
            return false
        }

        discoverySnapshot = LocalDiscoverySnapshot(
            envKeys: discoverySnapshot.envKeys,
            localServices: filtered,
            discoveredAtMs: max(1, nowMsProvider())
        )
        return true
    }

    // MARK: - Private Persistence & Migration

    private func loadOrMigrateSynchronously() {
        if FileManager.default.fileExists(atPath: profilesFileURL.path),
           let data = try? Data(contentsOf: profilesFileURL),
           let document = try? JSONDecoder().decode(ModelProfilesDocument.self, from: data) {
            var migrated = false
            let knownLocalIds: Set<String> = ["local_gateway", "ollama", "lm_studio", "mlx", "custom"]
            self.profiles = document.profiles.map { profile in
                if !profile.requiresAPIKey,
                   LlmHttpClient.isDefaultLocalGatewayEndpoint(profile.baseURL),
                   !knownLocalIds.contains(profile.providerId)
                {
                    migrated = true
                    var updated = profile
                    updated.providerId = "local_gateway"
                    updated.name = HolmKitL10n.isEnglish() ? "Local Gateway" : "本机网关"
                    return updated
                }
                return profile
            }
            if let activeId = document.activeProfileId,
               self.profiles.contains(where: { $0.id == activeId }) {
                self.activeProfileId = activeId
            } else {
                self.activeProfileId = nil
            }
            if migrated {
                persistProfilesDocument()
            }
            return
        }

        migrateFromLegacyDefaultsIfNeeded()
    }

    private func migrateFromLegacyDefaultsIfNeeded() {
        let rawPreset = userDefaults.string(forKey: Self.legacyPresetDefaultsKey)
        let rawBaseURL = userDefaults.string(forKey: Self.legacyBaseURLDefaultsKey)
        let rawModel = userDefaults.string(forKey: Self.legacyModelDefaultsKey)

        let hasLegacyDefaults = rawPreset != nil || rawBaseURL != nil || rawModel != nil
        let legacySecretPresent: Bool
        switch signingMode {
        case .stableTeamSigned:
            let existing = try? secretStore.loadSecret(for: OpenAICompatibleClient.defaultSecretAccount)
            legacySecretPresent = !(existing?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        case .adHocOrUnsigned:
            // Strictly avoid touching system Keychain during ad-hoc startup.
            legacySecretPresent = false
        }

        guard hasLegacyDefaults || legacySecretPresent else {
            profiles = []
            activeProfileId = nil
            return
        }

        let mappedProviderId = mapLegacyProviderId(rawPreset)
        let matchedPreset = preset(for: mappedProviderId) ?? preset(for: "openai")
        let finalProviderId = matchedPreset?.providerId ?? mappedProviderId

        let fallbackBaseURL = matchedPreset?.defaultBaseURL ?? "https://api.openai.com/v1"
        let trimmedBaseURL = rawBaseURL?.trimmingCharacters(in: .whitespacesAndNewlines)
        let candidateBaseURL = (trimmedBaseURL?.isEmpty == false) ? trimmedBaseURL! : fallbackBaseURL
        let normalizedBaseURL = (try? core.normalizeBaseURL(candidateBaseURL)) ?? candidateBaseURL

        // A missing legacy value must no longer synthesize the provider's former
        // default. Existing nonempty IDs have no selection provenance, so keep
        // them rather than clearing a user's choice based on the model name.
        let trimmedModel = rawModel?.trimmingCharacters(in: .whitespacesAndNewlines)
        let finalModelId = trimmedModel ?? ""

        let migrated = ModelProfile(
            id: UUID().uuidString,
            name: "默认配置",
            providerId: finalProviderId,
            protocolFamily: matchedPreset?.protocolFamily ?? .openAICompatible,
            baseURL: normalizedBaseURL,
            modelId: finalModelId,
            requiresAPIKey: matchedPreset?.requiresAPIKey ?? (finalProviderId != "local_gateway" && finalProviderId != "ollama" && finalProviderId != "lm_studio" && finalProviderId != "mlx"),
            secretAccount: OpenAICompatibleClient.defaultSecretAccount,
            sourceKind: .migratedLegacy
        )

        profiles = [migrated]
        activeProfileId = migrated.id
        persistProfilesDocument()
    }

    private func mapLegacyProviderId(_ rawPreset: String?) -> String {
        guard let raw = rawPreset?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return "openai"
        }
        if let mapped = Self.legacyCamelCaseMapping[raw] {
            return mapped
        }
        let lower = raw.lowercased()
        if preset(for: lower) != nil {
            return lower
        }
        return lower
    }

    private func persistProfilesDocument() {
        let dir = profilesFileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        let document = ModelProfilesDocument(
            schemaVersion: ModelProfilesDocument.currentSchemaVersion,
            activeProfileId: activeProfileId,
            profiles: profiles
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(document) else { return }
        try? data.write(to: profilesFileURL, options: .atomic)
    }

    private func syncAllReadinessAndSnapshot() {
        var nextReadiness: [String: ReadinessState] = [:]
        for profile in profiles {
            nextReadiness[profile.id] = evaluateReadiness(for: profile)
        }
        readinessByProfileId = nextReadiness
        let selectedProfile = activeProfile.flatMap { profile in
            profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : profile
        }
        if let selectedProfile {
            let cap = reasoningCapability(for: selectedProfile)
            let hasCatalog = hasFetchedModelCatalog(
                providerId: selectedProfile.providerId,
                baseURL: selectedProfile.baseURL,
                secretAccount: selectedProfile.secretAccount,
                apiKeyInput: nil
            )
            activeSnapshotBox.update(
                selectedProfile.toSnapshot(
                    reasoningCapability: cap,
                    hasVerifiedCatalog: hasCatalog
                )
            )
        } else {
            activeSnapshotBox.update(nil)
        }

        let nextVoiceIdentity = currentVoiceEndpointIdentity()
        if nextVoiceIdentity != lastVoiceEndpointIdentity {
            lastVoiceEndpointIdentity = nextVoiceIdentity
            discoveredTranscriptionModels = []
            transcriptionModelDiscoveryError = nil
        }
    }

    private func reconcileStoredReasoningEfforts(forCacheKey key: String) {
        guard let cachedModels = modelsByCacheKey[key]?.models else { return }
        let byId = Dictionary(uniqueKeysWithValues: cachedModels.map { ($0.rawId, $0) })
        var didMutate = false

        for idx in profiles.indices {
            let profileKey = cacheKey(
                providerId: profiles[idx].providerId,
                baseURL: profiles[idx].baseURL,
                secretAccount: profiles[idx].secretAccount,
                apiKeyInput: nil
            )
            guard profileKey == key else { continue }
            for (modelId, storedLevel) in profiles[idx].reasoningEffortByModel {
                guard let remote = byId[modelId] else { continue }
                if let cap = remote.reasoningCapability {
                    if !cap.isValidSelection(storedLevel) {
                        profiles[idx].reasoningEffortByModel.removeValue(forKey: modelId)
                        didMutate = true
                    }
                } else {
                    profiles[idx].reasoningEffortByModel.removeValue(forKey: modelId)
                    didMutate = true
                }
            }
        }

        if didMutate {
            persistProfilesDocument()
        }
    }

    private func enrichOllamaModelsWithShowCapabilities(
        _ models: [DiscoveredModelRaw],
        baseURL: String
    ) async -> [DiscoveredModelRaw] {
        guard !models.isEmpty else { return models }
        var enriched: [DiscoveredModelRaw] = []
        enriched.reserveCapacity(models.count)
        let probeLimit = min(models.count, 20)
        for (index, item) in models.enumerated() {
            if item.reasoningCapability != nil || index >= probeLimit {
                enriched.append(item)
                continue
            }
            let cap = await httpClient.fetchOllamaShowCapability(
                baseURL: baseURL,
                modelId: item.rawId,
                overrideSession: ollamaTagsSession
            )
            enriched.append(
                DiscoveredModelRaw(
                    rawId: item.rawId,
                    displayHint: item.displayHint,
                    ownedBy: item.ownedBy,
                    parameterSize: item.parameterSize,
                    reasoningCapability: cap
                )
            )
        }
        return enriched
    }

    private func seedLocalDiscoveryModelCache(for service: LocalServiceDiscovery) {
        let key = cacheKey(
            providerId: service.providerId,
            baseURL: service.baseURL,
            secretAccount: "",
            apiKeyInput: nil
        )
        modelsByCacheKey[key] = CachedModelList(
            cacheKey: key,
            models: service.models,
            fetchedAtMs: nowMsProvider()
        )
        modelFetchErrorsByCacheKey.removeValue(forKey: key)
    }

    private func localDiscoveryModels(for providerId: String, baseURL: String) -> [DiscoveredModelRaw]? {
        if let service = discoverySnapshot.localServices.first(where: {
            $0.providerId == providerId || areEquivalentLocalEndpoints($0.baseURL, baseURL)
        }) {
            return service.models
        }
        return nil
    }

    private func resolveEffectiveSecret(secretAccount: String?, apiKeyInput: String?) -> String? {
        if let apiKeyInput {
            let trimmed = apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? nil : trimmed
        }
        guard let account = secretAccount?.trimmingCharacters(in: .whitespacesAndNewlines),
              !account.isEmpty else {
            return nil
        }
        let stored = (try? secretStore.loadSecret(for: account))?.trimmingCharacters(in: .whitespacesAndNewlines)
        return (stored?.isEmpty == false) ? stored : nil
    }

    private func isSecretAccountReferenced(_ account: String, excludingProfileId: String? = nil) -> Bool {
        profiles.contains { profile in
            if let excludingProfileId, profile.id == excludingProfileId {
                return false
            }
            return profile.secretAccount == account
                || profile.sensitiveHeaderAccounts.values.contains(account)
        }
    }

    private func deleteSecretIfUnreferenced(_ account: String, excludingProfileId: String? = nil) {
        guard !account.isEmpty else { return }
        if !isSecretAccountReferenced(account, excludingProfileId: excludingProfileId) {
            try? secretStore.deleteSecret(for: account)
        }
    }

    public static func isSensitiveHeaderName(_ name: String) -> Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return sensitiveHeaderKeywords.contains(where: { lower.contains($0) })
    }

    private static func headerAccountSlug(_ name: String) -> String {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let allowed = CharacterSet.alphanumerics
        let scalars = lower.unicodeScalars.map { allowed.contains($0) ? Character($0) : "_" }
        return String(scalars)
    }

    private static func shortFingerprint(for secret: String) -> String {
        guard !secret.isEmpty else { return "none" }
        let digest = SHA256.hash(data: Data(secret.utf8))
        return digest.prefix(8).map { String(format: "%02x", $0) }.joined()
    }
}
