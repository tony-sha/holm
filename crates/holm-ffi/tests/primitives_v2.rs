//! WS-A Direction 3 §3.1 / §5.1: FFI flattening of the v2 primitives and chart forms.
//!
//! The UDL surface must stay zero-recursive and the new variants must cross the flat boundary
//! with all values intact (no `NaN`, no missing options).

use holm_ffi::{FfiChartType, FfiFlatNodeKind, FfiSegmentedOption};
use holm_ir::ChartType;
use holm_runtime::arena::{FlatNodeKind, ResolvedSegmentedOption};

#[test]
fn chart_type_v2_variants_map_to_ffi() {
    for (ir, ffi) in [
        (ChartType::Bar, FfiChartType::Bar),
        (ChartType::Line, FfiChartType::Line),
        (ChartType::Area, FfiChartType::Area),
        (ChartType::Pie, FfiChartType::Pie),
        (ChartType::HorizontalBar, FfiChartType::HorizontalBar),
    ] {
        let got: FfiChartType = ir.into();
        assert_eq!(got, ffi);
    }
}

#[test]
fn progress_bar_flattens_with_finite_ratio() {
    let kind = FlatNodeKind::ProgressBar {
        label: Some("今日饮水".to_string()),
        current: 1500.0,
        target: 2000.0,
        ratio: 0.75,
        subtitle: None,
        show_percentage: true,
        tone: None,
    };
    let ffi: FfiFlatNodeKind = kind.into();
    match ffi {
        FfiFlatNodeKind::ProgressBar {
            label,
            current,
            target,
            ratio,
            show_percentage,
            ..
        } => {
            assert_eq!(label.as_deref(), Some("今日饮水"));
            assert_eq!(current, 1500.0);
            assert_eq!(target, 2000.0);
            assert!((ratio - 0.75).abs() < 1e-9);
            assert!(ratio.is_finite());
            assert!(show_percentage);
        }
        other => panic!("expected FFI ProgressBar, got {other:?}"),
    }
}

#[test]
fn segmented_control_flattens_options_and_current_value() {
    let kind = FlatNodeKind::SegmentedControl {
        state_key: "kind_filter".to_string(),
        label: Some("类型".to_string()),
        current_value: "expense".to_string(),
        options: vec![
            ResolvedSegmentedOption {
                value: "all".to_string(),
                label: "全部".to_string(),
                icon: None,
            },
            ResolvedSegmentedOption {
                value: "expense".to_string(),
                label: "支出".to_string(),
                icon: Some("arrow.down".to_string()),
            },
        ],
    };
    let ffi: FfiFlatNodeKind = kind.into();
    match ffi {
        FfiFlatNodeKind::SegmentedControl {
            state_key,
            label,
            current_value,
            options,
        } => {
            assert_eq!(state_key, "kind_filter");
            assert_eq!(label.as_deref(), Some("类型"));
            assert_eq!(current_value, "expense");
            assert_eq!(
                options,
                vec![
                    FfiSegmentedOption {
                        value: "all".to_string(),
                        label: "全部".to_string(),
                        icon: None,
                    },
                    FfiSegmentedOption {
                        value: "expense".to_string(),
                        label: "支出".to_string(),
                        icon: Some("arrow.down".to_string()),
                    },
                ]
            );
        }
        other => panic!("expected FFI SegmentedControl, got {other:?}"),
    }
}
