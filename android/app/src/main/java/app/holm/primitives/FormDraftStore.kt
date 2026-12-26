package app.holm.primitives

import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.staticCompositionLocalOf
import app.holm.agent.AgentPendingImage
import app.holm.agent.SmartFormBarSummary
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiHolmValue

data class FormDraftKey(
    val viewId: String,
    val formNodeId: String,
    val recordId: String? = null,
)

data class FormShimmerPulse(
    val token: Long,
    val fields: Set<String>,
)

/**
 * ViewModel-scoped reactive form draft & capture-pack state coordinator keyed by
 * `(viewId, formNodeId, recordId?)` (Item 99 A10.5 & A11.2, parity with Apple `FormDraftStore`).
 *
 * - Survives navigation, sheet dismissal without submit, and recompositions.
 * - Tracks `FormFieldProvenance` (`DEFAULT` vs `MANUAL` vs `EXTRACTED` vs `ESTIMATED`) so
 *   AI/offline smart fill and `PromptStarter` cards overwrite untouched defaults without ever
 *   clobbering user-typed content.
 * - Seals cleared keys against post-submit empty write-backs, and coordinates `PromptStarter`
 *   -> `InlineComposer` expansion + prefill on the same page.
 */
class FormDraftStore {
    private val draftsMap = mutableStateMapOf<FormDraftKey, Map<String, FfiHolmValue>>()
    private val sourcesMap = mutableStateMapOf<FormDraftKey, Map<String, FormFieldProvenance>>()
    private val localErrorsMap = mutableStateMapOf<FormDraftKey, Map<String, String>>()
    private val notesMap = mutableStateMapOf<FormDraftKey, Map<String, String>>()
    private val adjustmentsMap = mutableStateMapOf<FormDraftKey, List<SmartFormQuickAdjustment>>()
    private val undoMap = mutableStateMapOf<FormDraftKey, SmartFormUndoSnapshot>()
    private val summaryMap = mutableStateMapOf<FormDraftKey, SmartFormBarSummary>()
    private val attachmentsMap = mutableStateMapOf<FormDraftKey, AgentPendingImage>()
    private val shimmerMap = mutableStateMapOf<FormDraftKey, FormShimmerPulse>()
    private val composerExpandedMap = mutableStateMapOf<FormDraftKey, Boolean>()
    private val naturalPreviewOpenMap = mutableStateMapOf<FormDraftKey, Boolean>()
    private val naturalInputTextMap = mutableStateMapOf<FormDraftKey, String>()
    private val sealedKeysSet = LinkedHashSet<FormDraftKey>()
    private var nextPulseToken: Long = 1L

    fun isEmptyValue(value: FfiHolmValue?): Boolean = when (value) {
        null, FfiHolmValue.Null -> true
        is FfiHolmValue.Text -> value.value.isEmpty()
        else -> false
    }

    fun isSealed(key: FormDraftKey): Boolean = key in sealedKeysSet

    fun hydrateIfNeeded(
        key: FormDraftKey,
        form: FfiFlatNodeKind.Form,
        fields: List<FormFieldSpec>,
        nowMs: Long,
    ) {
        val (initialDraft, initialSources) = HolmFormHelpers.buildInitialFormDraftWithSources(form, fields, nowMs)
        sealedKeysSet.remove(key)

        val existingDraft = draftsMap[key]
        if (existingDraft == null) {
            draftsMap[key] = initialDraft
            sourcesMap[key] = initialSources
        } else {
            val sysSet = form.systemFields.toSet()
            val mergedDraft = LinkedHashMap<String, FfiHolmValue>()
            val mergedSources = LinkedHashMap<String, FormFieldProvenance>()
            val existingSources = sourcesMap[key].orEmpty()

            for ((k, v) in existingDraft) {
                if (k !in sysSet) {
                    mergedDraft[k] = v
                }
            }
            for ((k, s) in existingSources) {
                if (k !in sysSet) {
                    mergedSources[k] = s
                }
            }
            for ((k, v) in initialDraft) {
                if (k !in sysSet && !mergedDraft.containsKey(k)) {
                    mergedDraft[k] = v
                    initialSources[k]?.let { mergedSources[k] = it }
                }
            }
            if (mergedDraft != existingDraft) {
                draftsMap[key] = mergedDraft
            }
            if (mergedSources != existingSources) {
                sourcesMap[key] = mergedSources
            }
        }
    }

    fun draft(key: FormDraftKey): Map<String, FfiHolmValue> = draftsMap[key].orEmpty()

    fun value(key: FormDraftKey, field: String): FfiHolmValue? = draftsMap[key]?.get(field)

    fun sources(key: FormDraftKey): Map<String, FormFieldProvenance> = sourcesMap[key].orEmpty()

    fun provenance(key: FormDraftKey, field: String): FormFieldProvenance? = sourcesMap[key]?.get(field)

    fun localErrors(key: FormDraftKey): Map<String, String> = localErrorsMap[key].orEmpty()

    fun estimationNotes(key: FormDraftKey): Map<String, String> = notesMap[key].orEmpty()

    fun quickAdjustments(key: FormDraftKey): List<SmartFormQuickAdjustment> = adjustmentsMap[key].orEmpty()

    fun undoSnapshot(key: FormDraftKey): SmartFormUndoSnapshot? = undoMap[key]

    fun barSummary(key: FormDraftKey): SmartFormBarSummary? = summaryMap[key]

    fun pendingAttachment(key: FormDraftKey): AgentPendingImage? = attachmentsMap[key]

    fun shimmerPulse(key: FormDraftKey): FormShimmerPulse? = shimmerMap[key]

    fun setValue(
        key: FormDraftKey,
        field: String,
        value: FfiHolmValue,
        provenance: FormFieldProvenance = FormFieldProvenance.MANUAL,
        liveError: String? = null,
    ) {
        if (key in sealedKeysSet) {
            if (isEmptyValue(value)) return
            sealedKeysSet.remove(key)
        }
        val nextDraft = LinkedHashMap(draftsMap[key].orEmpty())
        nextDraft[field] = value
        draftsMap[key] = nextDraft

        val nextSources = LinkedHashMap(sourcesMap[key].orEmpty())
        nextSources[field] = provenance
        sourcesMap[key] = nextSources

        if (provenance == FormFieldProvenance.MANUAL) {
            val existingNotes = notesMap[key]
            if (existingNotes != null && existingNotes.containsKey(field)) {
                val nextNotes = LinkedHashMap(existingNotes)
                nextNotes.remove(field)
                notesMap[key] = nextNotes
            }
        }

        val nextErrors = LinkedHashMap(localErrorsMap[key].orEmpty())
        if (liveError != null) {
            nextErrors[field] = liveError
        } else {
            nextErrors.remove(field)
        }
        localErrorsMap[key] = nextErrors
    }

    fun setLocalErrors(key: FormDraftKey, errors: Map<String, String>) {
        if (errors.isEmpty()) {
            localErrorsMap.remove(key)
        } else {
            localErrorsMap[key] = LinkedHashMap(errors)
        }
    }

    fun clearLocalErrors(key: FormDraftKey) {
        localErrorsMap.remove(key)
    }

    fun setPendingAttachment(key: FormDraftKey, image: AgentPendingImage?) {
        if (image == null) {
            attachmentsMap.remove(key)
        } else {
            attachmentsMap[key] = image
        }
    }

    fun triggerShimmer(key: FormDraftKey, fields: Set<String>) {
        if (fields.isEmpty()) {
            shimmerMap.remove(key)
        } else {
            shimmerMap[key] = FormShimmerPulse(token = nextPulseToken++, fields = fields)
        }
    }

    fun clearShimmer(key: FormDraftKey, matchingToken: Long? = null) {
        val current = shimmerMap[key] ?: return
        if (matchingToken == null || current.token == matchingToken) {
            shimmerMap.remove(key)
        }
    }

    fun applySmartFillOutcome(
        key: FormDraftKey,
        outcome: SmartFormFillOutcome,
        attachedImage: AgentPendingImage?,
        systemFields: Collection<String> = emptyList(),
    ): Set<String> {
        sealedKeysSet.remove(key)
        val (nextDraft, nextSources, newlyFilled, snapshot) = HolmFormHelpers.applySmartFormFill(
            currentDraft = draft(key),
            currentSources = sources(key),
            currentNotes = estimationNotes(key),
            currentAdjustments = quickAdjustments(key),
            outcome = outcome,
            systemFields = systemFields,
        )
        draftsMap[key] = nextDraft
        sourcesMap[key] = nextSources

        val nextNotes = LinkedHashMap(estimationNotes(key))
        nextNotes.putAll(outcome.estimationNotes)
        notesMap[key] = nextNotes

        if (outcome.quickAdjustments.isNotEmpty()) {
            adjustmentsMap[key] = outcome.quickAdjustments
        }
        undoMap[key] = snapshot
        if (attachedImage != null) {
            attachmentsMap[key] = attachedImage
        }
        val estimatedCount = newlyFilled.count { nextSources[it] == FormFieldProvenance.ESTIMATED }
        if (newlyFilled.isNotEmpty()) {
            summaryMap[key] = SmartFormBarSummary(
                filledCount = newlyFilled.size,
                estimatedCount = estimatedCount,
                isOfflineFallback = outcome.isOfflineFallback,
            )
            triggerShimmer(key, newlyFilled)
            val nextErrors = LinkedHashMap(localErrors(key))
            newlyFilled.forEach { nextErrors.remove(it) }
            localErrorsMap[key] = nextErrors
        } else {
            summaryMap.remove(key)
        }
        return newlyFilled
    }

    fun undoSmartFill(key: FormDraftKey) {
        val snap = undoMap.remove(key) ?: return
        draftsMap[key] = LinkedHashMap(snap.previousDraft)
        sourcesMap[key] = LinkedHashMap(snap.previousSources)
        notesMap[key] = LinkedHashMap(snap.previousNotes)
        adjustmentsMap[key] = snap.previousAdjustments
        summaryMap.remove(key)
        shimmerMap.remove(key)
    }

    fun replaceDraftAndSources(
        key: FormDraftKey,
        newDraft: Map<String, FfiHolmValue>,
        newSources: Map<String, FormFieldProvenance>,
    ) {
        sealedKeysSet.remove(key)
        draftsMap[key] = LinkedHashMap(newDraft)
        sourcesMap[key] = LinkedHashMap(newSources)
    }

    fun isComposerExpanded(key: FormDraftKey, defaultExpanded: Boolean): Boolean =
        composerExpandedMap[key] ?: defaultExpanded

    fun setComposerExpanded(key: FormDraftKey, expanded: Boolean) {
        composerExpandedMap[key] = expanded
    }

    fun isNaturalPreviewOpen(key: FormDraftKey): Boolean =
        naturalPreviewOpenMap[key] ?: false

    fun setNaturalPreviewOpen(key: FormDraftKey, open: Boolean) {
        naturalPreviewOpenMap[key] = open
    }

    fun naturalInputText(key: FormDraftKey): String =
        naturalInputTextMap[key].orEmpty()

    fun setNaturalInputText(key: FormDraftKey, text: String) {
        naturalInputTextMap[key] = text
    }

    /**
     * Expands the target `InlineComposer` on [viewId] and merges [prefillValues] while
     * strictly protecting any non-empty user-handwritten (`FormFieldProvenance.MANUAL`) field
     * (Item 99 A11.2 / E2E-2).
     */
    fun applyPromptStarterPrefill(
        viewId: String,
        targetFormId: String,
        prefillValues: Map<String, FfiHolmValue>,
        systemFields: Collection<String> = emptyList(),
    ): Set<String> {
        val key = FormDraftKey(viewId = viewId, formNodeId = targetFormId, recordId = null)
        sealedKeysSet.remove(key)
        composerExpandedMap[key] = true

        if (prefillValues.isEmpty()) return emptySet()

        val sysSet = systemFields.toSet()
        val nextDraft = LinkedHashMap(draft(key))
        val nextSources = LinkedHashMap(sources(key))
        val appliedFields = LinkedHashSet<String>()

        for ((field, value) in prefillValues) {
            if (field in sysSet) continue
            val existing = nextDraft[field]
            val existingSource = nextSources[field]
            if (HolmFormHelpers.isNonEmptyValue(existing) && existingSource == FormFieldProvenance.MANUAL) {
                continue
            }
            nextDraft[field] = value
            nextSources[field] = FormFieldProvenance.EXTRACTED
            appliedFields.add(field)
        }

        draftsMap[key] = nextDraft
        sourcesMap[key] = nextSources
        if (appliedFields.isNotEmpty()) {
            triggerShimmer(key, appliedFields)
            val nextErrors = LinkedHashMap(localErrors(key))
            appliedFields.forEach { nextErrors.remove(it) }
            localErrorsMap[key] = nextErrors
        }
        return appliedFields
    }

    fun clearDraft(key: FormDraftKey) {
        draftsMap.remove(key)
        sourcesMap.remove(key)
        localErrorsMap.remove(key)
        notesMap.remove(key)
        adjustmentsMap.remove(key)
        undoMap.remove(key)
        summaryMap.remove(key)
        attachmentsMap.remove(key)
        shimmerMap.remove(key)
        naturalPreviewOpenMap.remove(key)
        naturalInputTextMap.remove(key)
        sealedKeysSet.add(key)
    }
}

val LocalFormDraftStore = staticCompositionLocalOf<FormDraftStore?> { null }
