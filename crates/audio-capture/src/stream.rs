use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StreamError {
    #[error("no default input device available")]
    NoDefaultDevice,
    #[error("failed to query device config: {0}")]
    Config(#[from] cpal::DefaultStreamConfigError),
    #[error("failed to build audio stream: {0}")]
    Build(#[from] cpal::BuildStreamError),
    #[error("failed to start audio stream: {0}")]
    Play(#[from] cpal::PlayStreamError),
}

/// A chunk of interleaved f32 audio samples from the capture device.
pub struct AudioFrame {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

/// An active audio input stream. Frames are available via `next_frame`.
///
/// The stream runs on a system audio thread; this struct receives frames through
/// a bounded channel. When the channel is full, incoming frames are dropped
/// rather than blocking the audio callback.
pub struct AudioStream {
    /// Kept alive to maintain the stream.
    _stream: Stream,
    receiver: Receiver<AudioFrame>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioStream {
    /// Open the default input device and start streaming. Uses a bounded channel
    /// of 64 frames to avoid unbounded memory growth.
    pub fn start_default() -> Result<Self, StreamError> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or(StreamError::NoDefaultDevice)?;
        Self::start(&device)
    }

    pub fn start(device: &Device) -> Result<Self, StreamError> {
        let config = device.default_input_config()?;
        let sample_rate = config.sample_rate().0;
        let channels = config.channels();
        let (tx, rx) = sync_channel::<AudioFrame>(64);

        let stream = build_stream(device, &config.into(), tx, sample_rate, channels)?;
        stream.play()?;

        Ok(Self {
            _stream: stream,
            receiver: rx,
            sample_rate,
            channels,
        })
    }

    /// Try to receive the next available frame without blocking.
    pub fn next_frame(&self) -> Option<AudioFrame> {
        self.receiver.try_recv().ok()
    }
}

fn build_stream(
    device: &Device,
    config: &StreamConfig,
    tx: SyncSender<AudioFrame>,
    sample_rate: u32,
    channels: u16,
) -> Result<Stream, cpal::BuildStreamError> {
    let err_fn = |e| eprintln!("audio stream error: {e}");

    // CPAL may give us any sample format; convert to f32 in the callback.
    device.build_input_stream(
        config,
        move |data: &[f32], _| {
            let frame = AudioFrame {
                samples: data.to_vec(),
                sample_rate,
                channels,
            };
            // Drop frame if the consumer is behind; never block the audio thread.
            let _ = tx.try_send(frame);
        },
        err_fn,
        None,
    )
}
