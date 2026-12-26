package app.holm.theme

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.holm.R
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ThemeStudioSheet(
    currentSpec: HolmThemeSpec,
    systemIsDark: Boolean,
    onPreviewChange: (HolmThemeSpec) -> Unit,
    onApply: (HolmThemeSpec) -> Unit,
    onDismiss: () -> Unit,
    onAskAiRefineTheme: (() -> Unit)? = null,
) {
    var draft by remember(currentSpec) { mutableStateOf(currentSpec) }
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val previewDark = when (draft.colorMode) {
        ColorModePreference.SYSTEM -> when (draft.customDesign?.appearance) {
            ThemeAppearance.LIGHT -> false
            ThemeAppearance.DARK -> true
            else -> systemIsDark
        }
        ColorModePreference.LIGHT -> false
        ColorModePreference.DARK -> true
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text(
                text = stringResource(R.string.theme_studio_title),
                style = MaterialTheme.typography.titleLarge,
            )

            // A8: AI Custom Theme badge card when customDesign is active
            val activeCustom = draft.customDesign
            if (activeCustom != null) {
                val resolvedTokens = remember(draft, systemIsDark) {
                    HolmThemeTokens.resolve(draft, systemIsDark)
                }
                val swatchColors = listOfNotNull(
                    ContrastUtils.parseStrictHexArgb(activeCustom.canvasBg)?.let { Color(it) },
                    ContrastUtils.parseStrictHexArgb(activeCustom.cardBg)?.let { Color(it) },
                    ContrastUtils.parseStrictHexArgb(activeCustom.accent)?.let { Color(it) },
                    ContrastUtils.parseStrictHexArgb(activeCustom.inkPrimary)?.let { Color(it) },
                ).ifEmpty {
                    listOf(resolvedTokens.bgSurface, resolvedTokens.bgCard, resolvedTokens.accent, resolvedTokens.textPrimary)
                }
                val badgeShape = RoundedCornerShape(14.dp)
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(badgeShape)
                        .background(resolvedTokens.accent.copy(alpha = 0.09f))
                        .border(1.dp, resolvedTokens.accent.copy(alpha = 0.35f), badgeShape)
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = stringResource(R.string.theme_custom_badge),
                                style = MaterialTheme.typography.labelSmall,
                                color = resolvedTokens.accent,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = activeCustom.customThemeName?.takeIf { it.isNotBlank() }
                                    ?: stringResource(R.string.theme_custom_default_name),
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            swatchColors.forEach { swatch ->
                                Box(
                                    modifier = Modifier
                                        .size(16.dp)
                                        .clip(CircleShape)
                                        .background(swatch)
                                        .border(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.45f), CircleShape),
                                )
                            }
                        }
                    }
                    val metaParts = buildList {
                        activeCustom.cardRadius?.let { add(if (isChinese) "圆角 ${it}dp" else "Radius ${it}dp") }
                        if (draft.typography != TypographyKnob.AUTO) {
                            add(draft.typography.wireName)
                        }
                        activeCustom.appearance?.let { app ->
                            add(
                                when (app) {
                                    ThemeAppearance.LIGHT -> if (isChinese) "浅色外观" else "Light"
                                    ThemeAppearance.DARK -> if (isChinese) "深色外观" else "Dark"
                                    ThemeAppearance.SYSTEM -> if (isChinese) "跟随系统" else "System"
                                },
                            )
                        }
                    }
                    if (metaParts.isNotEmpty()) {
                        Text(
                            text = metaParts.joinToString(" · "),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedButton(
                            onClick = {
                                draft = draft.copy(customDesign = null, packPalette = null)
                                onPreviewChange(draft)
                            },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(stringResource(R.string.theme_reset_to_preset))
                        }
                        if (onAskAiRefineTheme != null) {
                            TextButton(
                                onClick = {
                                    onDismiss()
                                    onAskAiRefineTheme()
                                },
                            ) {
                                Text(stringResource(R.string.theme_refine_with_ai))
                            }
                        }
                    }
                }
            }

            // 12 creative theme cards
            LazyVerticalGrid(
                columns = GridCells.Fixed(2),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(312.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(ThemeStyle.entries) { style ->
                    val raw = HolmThemeCatalog.rawPalette(style, previewDark)
                    val selected = draft.style == style && draft.customDesign == null
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(raw.cornerRadiusDp.dp.coerceAtLeast(4.dp)))
                            .background(Color(raw.bgSurface))
                            .border(
                                width = if (selected) 2.dp else 1.dp,
                                color = if (selected) Color(raw.accent) else Color(raw.border),
                                shape = RoundedCornerShape(raw.cornerRadiusDp.dp.coerceAtLeast(4.dp)),
                            )
                            .clickable {
                                // Selecting any of the 12 presets clears custom AI overrides cleanly.
                                draft = draft.copy(style = style, customDesign = null, packPalette = null)
                                onPreviewChange(draft)
                            }
                            .padding(10.dp),
                    ) {
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Box(
                                    modifier = Modifier
                                        .size(10.dp)
                                        .clip(CircleShape)
                                        .background(Color(raw.accent)),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(
                                    text = stringResource(themeStyleLabelRes(style)),
                                    style = MaterialTheme.typography.labelLarge,
                                    color = Color(raw.textPrimary),
                                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                                    maxLines = 1,
                                )
                            }
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(22.dp)
                                    .clip(RoundedCornerShape(4.dp))
                                    .background(Color(raw.bgCard))
                                    .border(1.dp, Color(raw.border), RoundedCornerShape(4.dp)),
                            )
                        }
                    }
                }
            }

            // Color mode
            Text(stringResource(R.string.theme_mode_label), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ColorModePreference.entries.forEach { mode ->
                    FilterChip(
                        selected = draft.colorMode == mode,
                        onClick = {
                            draft = draft.copy(colorMode = mode)
                            onPreviewChange(draft)
                        },
                        label = {
                            Text(
                                when (mode) {
                                    ColorModePreference.SYSTEM -> stringResource(R.string.theme_mode_system)
                                    ColorModePreference.LIGHT -> stringResource(R.string.theme_mode_light)
                                    ColorModePreference.DARK -> stringResource(R.string.theme_mode_dark)
                                },
                            )
                        },
                    )
                }
            }

            // Knob 1: Accent
            Text(stringResource(R.string.theme_knob_accent), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                HolmThemeCatalog.curatedAccents.forEach { accentName ->
                    val swatch = HolmThemeCatalog.accentOverrideArgb(accentName, previewDark, draft.style) ?: 0xFF0071E3
                    val selected = draft.accent == accentName
                    Box(
                        modifier = Modifier
                            .size(30.dp)
                            .clip(CircleShape)
                            .background(Color(swatch))
                            .border(
                                width = if (selected) 2.5.dp else 1.dp,
                                color = if (selected) MaterialTheme.colorScheme.onSurface else Color.Transparent,
                                shape = CircleShape,
                            )
                            .clickable {
                                draft = draft.copy(accent = if (selected) null else accentName)
                                onPreviewChange(draft)
                            },
                    )
                }
            }

            // Knob 2: Surface
            Text(stringResource(R.string.theme_knob_surface), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SurfaceKnob.entries.forEach { knob ->
                    FilterChip(
                        selected = draft.surface == knob,
                        onClick = {
                            draft = draft.copy(surface = knob)
                            onPreviewChange(draft)
                        },
                        label = { Text(knob.wireName) },
                    )
                }
            }

            // Knob 3: Typography
            Text(stringResource(R.string.theme_knob_typography), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TypographyKnob.entries.forEach { knob ->
                    FilterChip(
                        selected = draft.typography == knob,
                        onClick = {
                            draft = draft.copy(typography = knob)
                            onPreviewChange(draft)
                        },
                        label = { Text(knob.wireName) },
                    )
                }
            }

            // Knob 4: Density
            Text(stringResource(R.string.theme_knob_density), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DensityKnob.entries.forEach { knob ->
                    FilterChip(
                        selected = draft.density == knob,
                        onClick = {
                            draft = draft.copy(density = knob)
                            onPreviewChange(draft)
                        },
                        label = { Text(knob.wireName) },
                    )
                }
            }

            // Optional banner
            Text(stringResource(R.string.theme_banner_label), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                BannerStyle.entries.forEach { banner ->
                    FilterChip(
                        selected = draft.banner == banner,
                        onClick = {
                            draft = draft.copy(banner = banner)
                            onPreviewChange(draft)
                        },
                        label = { Text(banner.wireName) },
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                OutlinedButton(
                    onClick = onDismiss,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_cancel))
                }
                Button(
                    onClick = { onApply(draft) },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_apply))
                }
            }
        }
    }
}

fun themeStyleLabelRes(style: ThemeStyle): Int = when (style) {
    ThemeStyle.NATIVE -> R.string.theme_style_native
    ThemeStyle.EDITORIAL_PAPER -> R.string.theme_style_editorial_paper
    ThemeStyle.SWISS_BRUTAL -> R.string.theme_style_swiss_brutal
    ThemeStyle.CYBER_TELEMETRY -> R.string.theme_style_cyber_telemetry
    ThemeStyle.BENTO_GLASS -> R.string.theme_style_bento_glass
    ThemeStyle.EINK_MONO -> R.string.theme_style_eink_mono
    ThemeStyle.WASHI_JOURNAL -> R.string.theme_style_washi_journal
    ThemeStyle.RETRO_ARCADE -> R.string.theme_style_retro_arcade
    ThemeStyle.FILM_STUDIO -> R.string.theme_style_film_studio
    ThemeStyle.BOTANICAL_ZEN -> R.string.theme_style_botanical_zen
    ThemeStyle.BLUEPRINT_ARCH -> R.string.theme_style_blueprint_arch
    ThemeStyle.WARM_CLAY -> R.string.theme_style_warm_clay
}
