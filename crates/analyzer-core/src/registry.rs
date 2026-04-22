use std::collections::HashMap;

use crate::traits::{BeatDetector, BpmEstimator, KeyDetector, PitchDetector};

pub struct BeatDetectorRegistration {
    pub name: &'static str,
    pub build: fn() -> Box<dyn BeatDetector>,
}
inventory::collect!(BeatDetectorRegistration);

pub struct BpmEstimatorRegistration {
    pub name: &'static str,
    pub build: fn() -> Box<dyn BpmEstimator>,
}
inventory::collect!(BpmEstimatorRegistration);

pub struct KeyDetectorRegistration {
    pub name: &'static str,
    pub build: fn() -> Box<dyn KeyDetector>,
}
inventory::collect!(KeyDetectorRegistration);

pub struct PitchDetectorRegistration {
    pub name: &'static str,
    pub build: fn() -> Box<dyn PitchDetector>,
}
inventory::collect!(PitchDetectorRegistration);

pub struct PluginRegistry {
    beat_detectors:  HashMap<String, Box<dyn BeatDetector>>,
    bpm_estimators:  HashMap<String, Box<dyn BpmEstimator>>,
    key_detectors:   HashMap<String, Box<dyn KeyDetector>>,
    pitch_detectors: HashMap<String, Box<dyn PitchDetector>>,
}

impl PluginRegistry {
    pub fn from_inventory() -> Self {
        let mut beat_detectors = HashMap::new();
        for r in inventory::iter::<BeatDetectorRegistration> {
            beat_detectors.insert(r.name.to_string(), (r.build)());
        }
        let mut bpm_estimators = HashMap::new();
        for r in inventory::iter::<BpmEstimatorRegistration> {
            bpm_estimators.insert(r.name.to_string(), (r.build)());
        }
        let mut key_detectors = HashMap::new();
        for r in inventory::iter::<KeyDetectorRegistration> {
            key_detectors.insert(r.name.to_string(), (r.build)());
        }
        let mut pitch_detectors = HashMap::new();
        for r in inventory::iter::<PitchDetectorRegistration> {
            pitch_detectors.insert(r.name.to_string(), (r.build)());
        }
        Self { beat_detectors, bpm_estimators, key_detectors, pitch_detectors }
    }

    pub fn take_beat_detector(&mut self, name: &str) -> Option<Box<dyn BeatDetector>> {
        self.beat_detectors.remove(name)
    }
    pub fn take_bpm_estimator(&mut self, name: &str) -> Option<Box<dyn BpmEstimator>> {
        self.bpm_estimators.remove(name)
    }
    pub fn take_key_detector(&mut self, name: &str) -> Option<Box<dyn KeyDetector>> {
        self.key_detectors.remove(name)
    }
    pub fn take_pitch_detector(&mut self, name: &str) -> Option<Box<dyn PitchDetector>> {
        self.pitch_detectors.remove(name)
    }

    pub fn return_beat_detector(&mut self, name: String, det: Box<dyn BeatDetector>) {
        self.beat_detectors.insert(name, det);
    }
    pub fn return_bpm_estimator(&mut self, name: String, est: Box<dyn BpmEstimator>) {
        self.bpm_estimators.insert(name, est);
    }
    pub fn return_key_detector(&mut self, name: String, det: Box<dyn KeyDetector>) {
        self.key_detectors.insert(name, det);
    }
    pub fn return_pitch_detector(&mut self, name: String, det: Box<dyn PitchDetector>) {
        self.pitch_detectors.insert(name, det);
    }

    pub fn beat_detector_names(&self) -> Vec<&str> {
        let mut v: Vec<_> = self.beat_detectors.keys().map(String::as_str).collect();
        v.sort_unstable(); v
    }
    pub fn bpm_estimator_names(&self) -> Vec<&str> {
        let mut v: Vec<_> = self.bpm_estimators.keys().map(String::as_str).collect();
        v.sort_unstable(); v
    }
    pub fn key_detector_names(&self) -> Vec<&str> {
        let mut v: Vec<_> = self.key_detectors.keys().map(String::as_str).collect();
        v.sort_unstable(); v
    }
    pub fn pitch_detector_names(&self) -> Vec<&str> {
        let mut v: Vec<_> = self.pitch_detectors.keys().map(String::as_str).collect();
        v.sort_unstable(); v
    }
}
