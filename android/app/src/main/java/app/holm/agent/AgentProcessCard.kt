package app.holm.agent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme

/**
 * Item 81 — Android processing-semantics process card.
 *
 * Mirrors Apple `AgentTalkBarView`'s tool-process capsule + expandable step list:
 * - Collapsed: the current running semantic step (or the last terminal step).
 * - Expanded: every step with its humanized params detail and, for failures, the
 *   always-visible error message.
 * - Raw tool name / error code / JSON are confined to an explicitly collapsed
 *   "technical details" area and never appear in the default copy.
 *
 * The component is purely presentational over [AgentToolStep]; all wording comes
 * from [AgentToolSemantics] / [AgentHumanCopy], so the 28-tool × 4-state matrix
 * is unit-tested at the source of truth.
 */
@Composable
fun AgentProcessCard(
    steps: List<AgentToolStep>,
    isRunning: Boolean,
    isChinese: Boolean,
    modifier: Modifier = Modifier,
) {
    if (steps.isEmpty()) return
    val theme = LocalHolmTheme.current
    var expanded by remember { mutableStateOf(false) }

    val displayStep = steps.lastOrNull { it.phase == AgentToolStepPhase.RUNNING }
        ?: steps.last()
    val hasFailure = steps.any { it.phase == AgentToolStepPhase.FAILED }
    val headerColor = when (displayStep.phase) {
        AgentToolStepPhase.FAILED -> theme.danger
        AgentToolStepPhase.SUCCEEDED -> theme.positive
        AgentToolStepPhase.CANCELLED -> theme.textSecondary
        AgentToolStepPhase.RUNNING -> theme.accent
    }

    Surface(
        shape = RoundedCornerShape(14.dp),
        color = theme.bgCard.copy(alpha = 0.96f),
        border = BorderStroke(1.dp, if (hasFailure) theme.danger.copy(alpha = 0.45f) else theme.border),
        modifier = modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
            // Collapsed capsule / header — tap to expand the per-step list.
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .clickable { expanded = !expanded }
                    .padding(vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                StepStateIcon(step = displayStep, isRunning = isRunning, tint = headerColor)
                Text(
                    text = displayStep.label,
                    style = MaterialTheme.typography.labelMedium,
                    color = theme.textPrimary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Icon(
                    imageVector = if (expanded) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
                    contentDescription = if (expanded) {
                        if (isChinese) "收起步骤" else "Collapse steps"
                    } else {
                        if (isChinese) "展开步骤" else "Expand steps"
                    },
                    tint = theme.textSecondary,
                    modifier = Modifier.size(18.dp),
                )
            }

            AnimatedVisibility(visible = expanded, enter = fadeIn(), exit = fadeOut()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 6.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    steps.forEachIndexed { index, step ->
                        ProcessStepRow(
                            step = step,
                            isChinese = isChinese,
                            showDivider = index != steps.lastIndex,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun StepStateIcon(
    step: AgentToolStep,
    isRunning: Boolean,
    tint: Color,
) {
    when (step.phase) {
        AgentToolStepPhase.RUNNING -> CircularProgressIndicator(
            modifier = Modifier.size(14.dp),
            strokeWidth = 2.dp,
            color = tint,
        )
        AgentToolStepPhase.SUCCEEDED -> Icon(
            imageVector = Icons.Rounded.CheckCircle,
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(15.dp),
        )
        AgentToolStepPhase.FAILED -> Icon(
            imageVector = Icons.Rounded.Error,
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(15.dp),
        )
        AgentToolStepPhase.CANCELLED -> Icon(
            imageVector = Icons.Rounded.Schedule,
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(15.dp),
        )
    }
}

@Composable
private fun ProcessStepRow(
    step: AgentToolStep,
    isChinese: Boolean,
    showDivider: Boolean,
) {
    val theme = LocalHolmTheme.current
    var technicalOpen by remember(step.id) { mutableStateOf(false) }
    val stateColor = when (step.phase) {
        AgentToolStepPhase.FAILED -> theme.danger
        AgentToolStepPhase.SUCCEEDED -> theme.positive
        AgentToolStepPhase.CANCELLED -> theme.textSecondary
        AgentToolStepPhase.RUNNING -> theme.accent
    }

    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Top,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            StepStateIcon(step = step, isRunning = step.phase == AgentToolStepPhase.RUNNING, tint = stateColor)
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = step.label,
                    style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.Medium),
                    color = theme.textPrimary,
                )

                // Humanized parameters detail (safe, no raw identifiers).
                if (!step.paramsDetail.isNullOrBlank()) {
                    Text(
                        text = step.paramsDetail,
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.textSecondary,
                    )
                }

                // Errors are ALWAYS visible for failed steps (never hidden behind
                // the technical toggle), matching Apple processStepRow.
                if (step.phase == AgentToolStepPhase.FAILED && !step.errorMessage.isNullOrBlank()) {
                    Text(
                        text = step.errorMessage,
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.danger,
                    )
                }

                // Explicitly opt-in raw technical area. Default copy stays clean.
                val hasTechnical = !step.argsJson.isNullOrBlank() ||
                    !step.resultJson.isNullOrBlank() ||
                    !step.errorCode.isNullOrBlank()
                if (hasTechnical) {
                    Text(
                        text = if (isChinese) "技术细节" else "Technical details",
                        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                        color = theme.accent,
                        modifier = Modifier
                            .clip(RoundedCornerShape(6.dp))
                            .clickable { technicalOpen = !technicalOpen }
                            .padding(vertical = 2.dp),
                    )
                    AnimatedVisibility(visible = technicalOpen, enter = fadeIn(), exit = fadeOut()) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(8.dp))
                                .background(theme.bgSurface)
                                .padding(8.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = "tool: ${step.toolName}",
                                style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                color = theme.textSecondary,
                            )
                            if (!step.errorCode.isNullOrBlank()) {
                                Text(
                                    text = "code: ${step.errorCode}",
                                    style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                    color = theme.danger,
                                )
                            }
                            step.argsJson?.takeIf { it.isNotBlank() }?.let { json ->
                                SelectionContainer {
                                    Text(
                                        text = "args: $json",
                                        style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                        color = theme.textSecondary,
                                    )
                                }
                            }
                            step.resultJson?.takeIf { it.isNotBlank() }?.let { json ->
                                SelectionContainer {
                                    Text(
                                        text = "result: $json",
                                        style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                        color = theme.textSecondary,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
        if (showDivider) {
            Spacer(modifier = Modifier.height(10.dp))
            androidx.compose.material3.HorizontalDivider(
                color = theme.border.copy(alpha = 0.5f),
                thickness = 0.5.dp,
            )
        }
    }
}
