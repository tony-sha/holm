//! Deterministic runtime resolvers for IR v1.0 (Holm v0.6.0):
//! - `LiveVector` (`liquid_cup`, `sprout_pot`, `budget_orb`)
//! - `LivingDiorama` (`dawn`/`day`/`dusk`/`night` + weather/flourish/beacon)
//! - `PebbleJar` deterministic FNV-1a 2D static settlement (`<= 60` pebbles)
//! - `VisualPlot` annotation computation (`Peak`/`Trough`/`Anomaly`/`PointIndex`)
//! - `tone_expr` safe evaluation returning [`Tone`].

use holm_ir::{LiveVectorPreset, PlotAnnotation, Tone, MAX_PEBBLES};
use serde::{Deserialize, Serialize};

/// Normalized frame state for `LivingScene(live_vector)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedLiveVectorFrame {
    pub preset: LiveVectorPreset,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub max_value: f64,
    pub ratio: f64,
    pub stage: u8,
    pub tone: Tone,
}

/// Resolves a normalized `[0.0, 1.0]` ratio, growth stage (`0..=5`), and semantic tone.
#[must_use]
pub fn resolve_live_vector_frame(
    preset: LiveVectorPreset,
    value: f64,
    max_value: f64,
    fallback_tone: Option<Tone>,
) -> ResolvedLiveVectorFrame {
    let safe_max = if max_value.is_finite() && max_value > 0.0 {
        max_value
    } else {
        match preset {
            LiveVectorPreset::SproutPot => 21.0,
            LiveVectorPreset::LiquidCup => 100.0,
            LiveVectorPreset::BudgetOrb => 100.0,
        }
    };
    let safe_val = if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    };
    let ratio = (safe_val / safe_max).clamp(0.0, 1.0);
    let stage = match preset {
        LiveVectorPreset::SproutPot => {
            let days = safe_val.round() as i64;
            match days {
                ..=0 => 0,
                1..=2 => 1,
                3..=6 => 2,
                7..=13 => 3,
                14..=20 => 4,
                _ => 5,
            }
        }
        _ => (ratio * 5.0).round().clamp(0.0, 5.0) as u8,
    };
    let tone = match preset {
        LiveVectorPreset::LiquidCup => {
            if ratio > 0.8 {
                Tone::Warning
            } else {
                fallback_tone.unwrap_or(Tone::Accent)
            }
        }
        LiveVectorPreset::SproutPot => {
            if stage >= 5 {
                Tone::Positive
            } else {
                fallback_tone.unwrap_or(Tone::Positive)
            }
        }
        LiveVectorPreset::BudgetOrb => {
            let raw_ratio = safe_val / safe_max;
            if raw_ratio > 0.95 {
                Tone::Danger
            } else if raw_ratio >= 0.70 {
                Tone::Warning
            } else {
                Tone::Positive
            }
        }
    };
    ResolvedLiveVectorFrame {
        preset,
        value: safe_val,
        max_value: safe_max,
        ratio,
        stage,
        tone,
    }
}

/// Resolved environment state for `LivingScene(living_diorama)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedDioramaState {
    /// `"dawn" | "day" | "dusk" | "night"`.
    pub day_phase: String,
    /// `"sunny" | "cloudy" | "rainy" | "breezy"`.
    pub weather: String,
    /// `0..=4`.
    pub flourish_level: u8,
    pub beacon_lit: bool,
}

/// Computes local day phase from local hour `0..=23`.
#[must_use]
pub fn resolve_day_phase(local_hour: u32) -> &'static str {
    match local_hour % 24 {
        5..=7 => "dawn",
        8..=16 => "day",
        17..=19 => "dusk",
        _ => "night",
    }
}

/// Input item for deterministic `PebbleJar` settlement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PebbleSeedItem {
    pub record_id: String,
    pub label: String,
    pub value: f64,
    pub tone: Tone,
}

/// Settled pebble coordinate in normalized jar space (`x ∈ [0,1]`, `y ∈ [0,1]`, `0 = top`, `1 = bottom`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettledPebble {
    pub record_id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub rotation: f64,
    pub tone: Tone,
}

/// Deterministic static settlement result for `PebbleJar`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettledPebbleJar {
    pub pebbles: Vec<SettledPebble>,
    pub overflow_count: usize,
}

fn fnv1a_hash(s: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Deterministically settles up to `capacity.min(MAX_PEBBLES)` pebbles using 240 steps of
/// lightweight 2D rigid-body physics (zero RNG, zero NaN).
#[must_use]
pub fn settle_pebble_jar_static(
    items: &[PebbleSeedItem],
    capacity: Option<u16>,
) -> SettledPebbleJar {
    let cap = capacity
        .map(|c| usize::from(c).clamp(1, MAX_PEBBLES))
        .unwrap_or(MAX_PEBBLES);
    let overflow_count = items.len().saturating_sub(cap);
    let slice = &items[..items.len().min(cap)];
    if slice.is_empty() {
        return SettledPebbleJar {
            pebbles: Vec::new(),
            overflow_count,
        };
    }

    struct Body {
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        r: f64,
        rot: f64,
    }

    let mut bodies: Vec<Body> = slice
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let h = fnv1a_hash(&item.record_id);
            let frac_x = ((h & 0xffff) as f64) / 65_535.0;
            let frac_r = (((h >> 16) & 0xff) as f64) / 255.0;
            let r = (0.055 + frac_r * 0.025).clamp(0.05, 0.085);
            let x = (r + 0.08 + frac_x * (1.0 - 2.0 * r - 0.16)).clamp(r, 1.0 - r);
            let y = 0.08 + (i as f64) * 0.02;
            let rot = (((h >> 24) & 0xff) as f64 / 255.0 - 0.5) * 0.5;
            Body {
                x,
                y,
                vx: 0.0,
                vy: 0.0,
                r,
                rot,
            }
        })
        .collect();

    let dt = 1.0 / 120.0;
    let g = 3.2;
    let restitution = 0.42;
    let damping = 0.88;

    for _ in 0..240 {
        for b in &mut bodies {
            b.vy += g * dt;
            b.x += b.vx * dt;
            b.y += b.vy * dt;
            if b.x < b.r + 0.04 {
                b.x = b.r + 0.04;
                b.vx = -b.vx * restitution;
            } else if b.x > 0.96 - b.r {
                b.x = 0.96 - b.r;
                b.vx = -b.vx * restitution;
            }
            if b.y > 0.95 - b.r {
                b.y = 0.95 - b.r;
                b.vy = -b.vy * restitution;
                b.vx *= damping;
            }
        }
        // Two positional relaxation passes.
        for _ in 0..2 {
            let n = bodies.len();
            for i in 0..n {
                for j in (i + 1)..n {
                    let dx = bodies[j].x - bodies[i].x;
                    let dy = bodies[j].y - bodies[i].y;
                    let min_dist = bodies[i].r + bodies[j].r;
                    let dist_sq = dx * dx + dy * dy;
                    if dist_sq < min_dist * min_dist {
                        let dist = dist_sq.sqrt().max(1e-6);
                        let nx = dx / dist;
                        let ny = dy / dist;
                        let overlap = (min_dist - dist) * 0.5;
                        bodies[i].x -= nx * overlap;
                        bodies[i].y -= ny * overlap;
                        bodies[j].x += nx * overlap;
                        bodies[j].y += ny * overlap;
                        bodies[i].x = bodies[i].x.clamp(bodies[i].r + 0.04, 0.96 - bodies[i].r);
                        bodies[j].x = bodies[j].x.clamp(bodies[j].r + 0.04, 0.96 - bodies[j].r);
                        bodies[i].y = bodies[i].y.clamp(bodies[i].r, 0.95 - bodies[i].r);
                        bodies[j].y = bodies[j].y.clamp(bodies[j].r, 0.95 - bodies[j].r);
                    }
                }
            }
        }
    }

    let pebbles = slice
        .iter()
        .zip(bodies)
        .map(|(item, b)| SettledPebble {
            record_id: item.record_id.clone(),
            label: item.label.clone(),
            x: b.x.clamp(0.0, 1.0),
            y: b.y.clamp(0.0, 1.0),
            radius: b.r,
            rotation: b.rot,
            tone: item.tone,
        })
        .collect();

    SettledPebbleJar {
        pebbles,
        overflow_count,
    }
}

/// Resolved point annotation for `VisualPlot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedPlotAnnotation {
    pub index: usize,
    pub label: String,
    pub tone: Tone,
}

/// Computes deterministic annotations (`Peak`, `Trough`, `Anomaly` guarded for `< 4` samples, `PointIndex`).
#[must_use]
pub fn compute_plot_annotations(
    values: &[f64],
    annotations: &[PlotAnnotation],
) -> Vec<ResolvedPlotAnnotation> {
    if values.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ann in annotations {
        match ann {
            PlotAnnotation::Peak { label, tone } => {
                if let Some((idx, _)) = values
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_finite())
                    .max_by(|a, b| a.1.total_cmp(b.1))
                {
                    out.push(ResolvedPlotAnnotation {
                        index: idx,
                        label: label.clone().unwrap_or_else(|| "峰值".to_string()),
                        tone: tone.unwrap_or(Tone::Accent),
                    });
                }
            }
            PlotAnnotation::Trough { label, tone } => {
                if let Some((idx, _)) = values
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_finite())
                    .min_by(|a, b| a.1.total_cmp(b.1))
                {
                    out.push(ResolvedPlotAnnotation {
                        index: idx,
                        label: label.clone().unwrap_or_else(|| "谷值".to_string()),
                        tone: tone.unwrap_or(Tone::Neutral),
                    });
                }
            }
            PlotAnnotation::Anomaly {
                z_threshold,
                label,
                tone,
            } => {
                let finite: Vec<(usize, f64)> = values
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_finite())
                    .map(|(i, v)| (i, *v))
                    .collect();
                if finite.len() < 4 {
                    continue;
                }
                let mean = finite.iter().map(|(_, v)| v).sum::<f64>() / finite.len() as f64;
                let var = finite
                    .iter()
                    .map(|(_, v)| (v - mean) * (v - mean))
                    .sum::<f64>()
                    / finite.len() as f64;
                let std_dev = var.sqrt();
                if !std_dev.is_finite() || std_dev <= 1e-9 {
                    continue;
                }
                let thresh = z_threshold.unwrap_or(2.0).max(0.5);
                for (idx, val) in finite {
                    if ((val - mean) / std_dev).abs() >= thresh {
                        out.push(ResolvedPlotAnnotation {
                            index: idx,
                            label: label.clone().unwrap_or_else(|| "异常".to_string()),
                            tone: tone.unwrap_or(Tone::Danger),
                        });
                    }
                }
            }
            PlotAnnotation::PointIndex { index, label, tone } => {
                if *index < values.len() {
                    out.push(ResolvedPlotAnnotation {
                        index: *index,
                        label: label.clone(),
                        tone: tone.unwrap_or(Tone::Accent),
                    });
                }
            }
        }
    }
    out
}

/// Maps a pebble label deterministically onto one of four chromatic mineral tones
/// when no explicit `tone_field` is bound on the `PebbleJar`.
#[must_use]
pub fn deterministic_pebble_tone(label: &str) -> Tone {
    const PALETTE: [Tone; 4] = [Tone::Positive, Tone::Accent, Tone::Warning, Tone::Danger];
    let idx = (fnv1a_hash(label.trim()) as usize) % PALETTE.len();
    PALETTE[idx]
}

/// Safely resolves a `tone_expr` evaluation string into [`Tone`], falling back to `fallback`.
#[must_use]
pub fn resolve_tone_str(evaluated: &str, fallback: Option<Tone>) -> Tone {
    Tone::from_expr_str(evaluated)
        .or(fallback)
        .unwrap_or(Tone::Neutral)
}
