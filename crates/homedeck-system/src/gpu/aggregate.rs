//! Turning the per-instance GPU counters of Windows into one load figure, the way Task
//! Manager does.

use std::collections::BTreeMap;

const ENGINE_TYPE_MARKER: &str = "_engtype_";

/// The engine type of an instance such as
/// `pid_1234_luid_0x00000000_0x0000D1E5_phys_0_eng_0_engtype_3D`.
fn engine_type(instance: &str) -> Option<&str> {
    let (_, kind) = instance.rsplit_once(ENGINE_TYPE_MARKER)?;
    (!kind.is_empty()).then_some(kind)
}

/// Utilization within one engine type is summed over every process and engine, and the
/// busiest type is the GPU's load. `None` when no instance names an engine type.
pub(crate) fn utilization_percent(instances: &[(String, f64)]) -> Option<f32> {
    let mut per_type: BTreeMap<&str, f64> = BTreeMap::new();
    for (name, value) in instances {
        let Some(kind) = engine_type(name) else {
            continue;
        };
        if value.is_finite() {
            *per_type.entry(kind).or_default() += value.max(0.0);
        }
    }
    per_type
        .into_values()
        .reduce(f64::max)
        .map(|busiest| busiest.clamp(0.0, 100.0) as f32)
}

/// Bytes summed over every adapter instance; `None` when there is none.
pub(crate) fn memory_bytes(instances: &[(String, f64)]) -> Option<u64> {
    let mut seen = false;
    let mut sum = 0.0f64;
    for (_, value) in instances {
        if value.is_finite() {
            seen = true;
            sum += value.max(0.0);
        }
    }
    seen.then_some(sum as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(name: &str, value: f64) -> (String, f64) {
        (name.to_owned(), value)
    }

    const PREFIX: &str = "luid_0x00000000_0x0000D1E5_phys_0";

    #[test]
    fn engine_type_is_the_suffix_after_the_last_marker() {
        assert_eq!(
            engine_type("pid_1234_luid_0x00000000_0x0000D1E5_phys_0_eng_0_engtype_3D"),
            Some("3D")
        );
        assert_eq!(
            engine_type("pid_8_luid_0x0_0x1_phys_0_eng_5_engtype_VideoDecode"),
            Some("VideoDecode")
        );
        assert_eq!(engine_type("pid_8_eng_5"), None);
        assert_eq!(engine_type("x_engtype_"), None);
    }

    #[test]
    fn utilization_sums_a_type_and_takes_the_busiest_type() {
        let instances = [
            instance(&format!("pid_1_{PREFIX}_eng_0_engtype_3D"), 20.0),
            instance(&format!("pid_2_{PREFIX}_eng_0_engtype_3D"), 15.5),
            instance(&format!("pid_2_{PREFIX}_eng_1_engtype_Copy"), 30.0),
            instance(&format!("pid_3_{PREFIX}_eng_2_engtype_VideoDecode"), 10.0),
        ];
        assert_eq!(utilization_percent(&instances), Some(35.5));
    }

    #[test]
    fn utilization_is_clamped_and_ignores_unusable_values() {
        let instances = [
            instance(&format!("pid_1_{PREFIX}_eng_0_engtype_3D"), 90.0),
            instance(&format!("pid_2_{PREFIX}_eng_0_engtype_3D"), 70.0),
            instance(&format!("pid_3_{PREFIX}_eng_0_engtype_Copy"), f64::NAN),
            instance("pid_4_without_an_engine_type", 500.0),
            instance(&format!("pid_5_{PREFIX}_eng_0_engtype_Compute_0"), -3.0),
        ];
        assert_eq!(utilization_percent(&instances), Some(100.0));
    }

    #[test]
    fn utilization_without_engines_is_none() {
        assert_eq!(utilization_percent(&[]), None);
        assert_eq!(utilization_percent(&[instance("pid_1_nothing", 5.0)]), None);
    }

    #[test]
    fn idle_engines_give_zero() {
        let instances = [instance(&format!("pid_1_{PREFIX}_eng_0_engtype_3D"), 0.0)];
        assert_eq!(utilization_percent(&instances), Some(0.0));
    }

    #[test]
    fn engine_type_uses_the_last_marker_and_is_case_sensitive() {
        assert_eq!(engine_type("a_engtype_x_engtype_Copy"), Some("Copy"));
        assert_eq!(engine_type("pid_1_ENGTYPE_3D"), None);
        assert_eq!(engine_type(""), None);
        assert_eq!(engine_type("_engtype_3D"), Some("3D"));
    }

    #[test]
    fn engine_types_that_differ_only_in_suffix_stay_separate() {
        let instances = [
            instance(&format!("pid_1_{PREFIX}_eng_0_engtype_Compute_0"), 40.0),
            instance(&format!("pid_2_{PREFIX}_eng_1_engtype_Compute_1"), 40.0),
        ];
        assert_eq!(utilization_percent(&instances), Some(40.0));
    }

    #[test]
    fn infinite_values_are_ignored() {
        let instances = [
            instance(&format!("pid_1_{PREFIX}_eng_0_engtype_3D"), f64::INFINITY),
            instance(&format!("pid_2_{PREFIX}_eng_0_engtype_3D"), 12.0),
        ];
        assert_eq!(utilization_percent(&instances), Some(12.0));
        assert_eq!(
            memory_bytes(&[instance("a", f64::INFINITY), instance("b", 8.0)]),
            Some(8)
        );
    }

    #[test]
    fn negative_memory_counts_as_zero_but_is_still_a_reading() {
        assert_eq!(memory_bytes(&[instance("a", -4.0)]), Some(0));
    }

    #[test]
    fn memory_sums_over_adapters() {
        let instances = [
            instance("luid_0x00000000_0x0000D1E5_phys_0", 1_000.0),
            instance("luid_0x00000000_0x0000AAAA_phys_0", 2_500.0),
        ];
        assert_eq!(memory_bytes(&instances), Some(3_500));
        assert_eq!(memory_bytes(&[]), None);
        assert_eq!(memory_bytes(&[instance("x", f64::NAN)]), None);
    }
}
