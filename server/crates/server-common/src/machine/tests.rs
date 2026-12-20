use std::collections::HashMap;

use pretty_assertions::assert_eq;

use super::*;

fn machine(vars: &[(&str, &str)], probes: &Probes) -> Machine {
    let vars: HashMap<String, String> = vars
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    Machine::from_sources(&|name| vars.get(name).cloned(), probes)
}

const LAPTOP: Probes = Probes {
    cpus: || 12,
    memory_mb: || Some(10_240),
    gpu: || {
        Some(Gpu {
            name: "NVIDIA GeForce RTX 3050 6GB Laptop GPU".into(),
            memory_mb: 6144,
        })
    },
};
const PC: Probes = Probes {
    cpus: || 22,
    memory_mb: || None,
    gpu: || None,
};

#[test]
fn detection_reports_what_the_machine_has() {
    let found = machine(&[], &LAPTOP);
    assert_eq!(found.cpus, 12);
    assert_eq!(found.memory_mb, Some(10_240));
    assert_eq!(found.gpu_memory_mb(), 6144);
    assert!(
        !found.local_model,
        "a local model is declared, never guessed"
    );
    assert_eq!(machine(&[], &PC).gpu, None);
}

#[test]
fn every_value_can_be_set_by_hand() {
    let set = machine(
        &[
            ("HOMEDECK_CPUS", "4"),
            ("HOMEDECK_MEMORY_MB", "8000"),
            ("HOMEDECK_GPU", "RTX 3050:4096"),
            ("HOMEDECK_LOCAL_MODEL", "on"),
        ],
        &PC,
    );
    assert_eq!(
        set,
        Machine {
            cpus: 4,
            memory_mb: Some(8000),
            gpu: Some(Gpu {
                name: "RTX 3050".into(),
                memory_mb: 4096
            }),
            local_model: true,
        }
    );
    assert_eq!(machine(&[("HOMEDECK_GPU", "none")], &LAPTOP).gpu, None);
}

#[test]
fn nonsense_settings_fall_back_to_detection() {
    let found = machine(
        &[
            ("HOMEDECK_CPUS", "0"),
            ("HOMEDECK_MEMORY_MB", "lots"),
            ("HOMEDECK_GPU", "fast"),
            ("HOMEDECK_LOCAL_MODEL", "yes"),
        ],
        &LAPTOP,
    );
    assert_eq!(found.cpus, 12);
    assert_eq!(found.memory_mb, Some(10_240));
    assert_eq!(
        found.gpu, None,
        "a declared card that does not parse is no card"
    );
    assert!(!found.local_model, "only `on` turns the local model on");
}

#[test]
fn nvidia_smi_lines_parse() {
    assert_eq!(
        parse_gpu("NVIDIA GeForce RTX 3050 6GB Laptop GPU, 6144"),
        Some(Gpu {
            name: "NVIDIA GeForce RTX 3050 6GB Laptop GPU".into(),
            memory_mb: 6144
        })
    );
    assert_eq!(parse_gpu("no card here"), None);
    assert_eq!(parse_gpu(", 4096"), None);
    assert_eq!(parse_gpu("card, 0"), None);
}

#[test]
fn worker_threads_keep_some_for_the_rest_and_never_reach_zero() {
    let laptop = machine(&[], &LAPTOP);
    assert_eq!(laptop.worker_threads(4), 8);
    assert_eq!(laptop.worker_threads(40), 1);
}
