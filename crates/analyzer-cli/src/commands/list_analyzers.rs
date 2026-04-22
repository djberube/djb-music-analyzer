use analyzer_core::PluginRegistry;

pub fn run() {
    let registry = PluginRegistry::from_inventory();
    println!("Beat detectors:  {}", registry.beat_detector_names().join(", "));
    println!("BPM estimators:  {}", registry.bpm_estimator_names().join(", "));
    println!("Key detectors:   {}", registry.key_detector_names().join(", "));
    println!("Pitch detectors: {}", registry.pitch_detector_names().join(", "));
}
