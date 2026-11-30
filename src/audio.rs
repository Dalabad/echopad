use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player as Sink, Source};
use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Decode up to the first minute of `path` and return its loudness gain.
pub fn measure_gain(path: &Path) -> Result<f32, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let source = Decoder::try_from(file).map_err(|e| e.to_string())?;
    let channels = u16::from(source.channels()) as usize;
    let rate = u32::from(source.sample_rate());
    let limit = rate as usize * channels * 60;
    Ok(crate::loudness::gain_for(source.take(limit), channels, rate))
}

pub fn list_outputs() -> Vec<String> {
    let host = cpal::default_host();
    host.output_devices()
        .map(|it| it.filter_map(|d| d.description().ok().map(|x| x.name().to_string())).collect())
        .unwrap_or_default()
}

/// One running playback; lets the UI show how far along it is.
pub struct Playback {
    sink: Arc<Sink>,
    total: Option<Duration>,
}

impl Playback {
    /// Fraction played (0..=1), or None when the file does not report its length.
    pub fn progress(&self) -> Option<f32> {
        let total = self.total?.as_secs_f32();
        (total > 0.).then(|| (self.sink.get_pos().as_secs_f32() / total).min(1.))
    }

    pub fn done(&self) -> bool {
        self.sink.empty()
    }
}

pub struct Player {
    // Kept alive so the stream keeps running.
    sink_handle: MixerDeviceSink,
    active: Arc<Mutex<Vec<Arc<Sink>>>>,
}

impl Player {
    pub fn new(device_name: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = match device_name {
            Some(name) => host
                .output_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.description().map(|x| x.name() == name).unwrap_or(false))
                .or_else(|| host.default_output_device()),
            None => host.default_output_device(),
        }
        .ok_or("no output device")?;
        let sink_handle = DeviceSinkBuilder::from_device(device)
            .map_err(|e| e.to_string())?
            .open_stream()
            .map_err(|e| e.to_string())?;
        Ok(Self { sink_handle, active: Arc::new(Mutex::new(vec![])) })
    }

    /// `volume` is the master slider; `gain` is the per-sound loudness correction (1.0 = none).
    pub fn play(&self, path: &Path, volume: f32, gain: f32) -> Result<Playback, String> {
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let source = Decoder::try_from(file).map_err(|e| e.to_string())?;
        let total = source.total_duration();
        let sink = Arc::new(Sink::connect_new(self.sink_handle.mixer()));
        sink.set_volume(volume * gain);
        sink.append(source);
        let mut active = self.active.lock().unwrap();
        active.retain(|s| !s.empty());
        active.push(sink.clone());
        Ok(Playback { sink, total })
    }

    pub fn stop_all(&self) {
        for s in self.active.lock().unwrap().drain(..) {
            s.stop();
        }
    }
}
