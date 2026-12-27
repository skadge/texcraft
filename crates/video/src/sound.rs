//! The system's sound output. No device, or none that can be reached, is an error in words, never
//! a failure of the video.

use std::any::Any;

use crate::{Fill, Speakers};

pub struct System;

#[cfg(target_os = "linux")]
impl Speakers for System {
    /// The server converts.
    fn rate(&self, rate: u32) -> u32 {
        rate.min(192_000)
    }

    fn open(&self, rate: u32, fill: Fill) -> Result<Box<dyn Any>, String> {
        linux::open(rate, fill).map(|s| Box::new(s) as Box<dyn Any>)
    }
}

/// PulseAudio's protocol over its socket; PipeWire answers it too.
#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
    use std::time::Duration;

    use futures::executor::block_on;
    use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
    use pulseaudio::protocol::{ChannelMap, ChannelVolume, DEFAULT_SINK, PlaybackStreamParams, SampleFormat, SampleSpec};
    use pulseaudio::{AsPlaybackSource, Client};

    use crate::Fill;

    /// Two channels of four bytes.
    const FRAME: usize = 8;
    /// The length of the protocol's cookie, in bytes.
    const COOKIE: usize = 256;
    /// The sound the server holds, in seconds: enough for a busy computer, little enough that a
    /// pause is heard at once.
    const BUFFER: f64 = 0.1;
    /// How long the server may take to answer.
    const ANSWER: Duration = Duration::from_secs(3);

    /// Ends the stream when dropped.
    pub struct Stream {
        _end: Sender<()>,
        ended: Arc<AtomicBool>,
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.ended.store(true, Ordering::Relaxed);
        }
    }

    /// The stream lives on a thread of its own: a server that does not answer holds up nobody.
    pub fn open(rate: u32, fill: Fill) -> Result<Stream, String> {
        let (end, over) = channel::<()>();
        let (tell, told) = channel();
        let ended = Arc::new(AtomicBool::new(false));
        let its = Arc::clone(&ended);
        let run = move || {
            // Dropping either ends it.
            let (_client, stream, device_latency) = match connect(rate, fill, its) {
                Ok(s) => s,
                Err(e) => return drop(tell.send(Err(e))),
            };
            if tell.send(Ok(())).is_err() {
                return;
            }
            while over.recv_timeout(Duration::from_millis(500)) == Err(RecvTimeoutError::Timeout) {
                match block_on(stream.timing_info()) {
                    Ok(t) => device_latency.store(t.sink_usec, Ordering::Relaxed),
                    Err(_) => return,
                }
            }
        };
        std::thread::Builder::new().name("texcraft-video-out".to_owned()).spawn(run).map_err(|e| e.to_string())?;
        told.recv_timeout(ANSWER).map_err(|_| "the sound server does not answer".to_owned())??;
        Ok(Stream { _end: end, ended })
    }

    type Connected = (Client, pulseaudio::PlaybackStream, Arc<AtomicU64>);

    fn connect(rate: u32, mut fill: Fill, ended: Arc<AtomicBool>) -> Result<Connected, String> {
        let socket = pulseaudio::socket_path_from_env().ok_or_else(|| "no sound server is running".to_owned())?;
        let socket = std::os::unix::net::UnixStream::connect(socket).map_err(|e| e.to_string())?;
        // For a server that answers this user without a cookie (PipeWire, or in a sandbox), which
        // still wants one of the right length.
        let cookie = pulseaudio::cookie_path_from_env().and_then(|p| std::fs::read(p).ok()).filter(|c| c.len() == COOKIE);
        let client = Client::new_unix(c"TeXCraft", socket, Some(cookie.unwrap_or_else(|| vec![0; COOKIE]))).map_err(|e| e.to_string())?;
        let target = (f64::from(rate) * BUFFER) as usize * FRAME;
        let latency = Arc::new(AtomicU64::new(0));
        let device = Arc::clone(&latency);
        let mut block: Vec<[f32; 2]> = Vec::new();
        let source = move |out: &mut [u8]| {
            // What the server does not ask for, it still holds.
            let held = target.saturating_sub(out.len()) as f64 / FRAME as f64 / f64::from(rate);
            block.resize(out.len() / FRAME, [0.0; 2]);
            if ended.load(Ordering::Relaxed) {
                block.fill([0.0; 2]);
            } else {
                fill(&mut block, held + device.load(Ordering::Relaxed) as f64 / 1e6);
            }
            out.fill(0);
            for (to, from) in out.chunks_exact_mut(FRAME / 2).zip(block.as_flattened()) {
                to.copy_from_slice(&from.to_le_bytes());
            }
            out.len()
        };
        let params = PlaybackStreamParams {
            sample_spec: SampleSpec { format: SampleFormat::Float32Le, channels: 2, sample_rate: rate },
            channel_map: ChannelMap::stereo(),
            cvolume: Some(ChannelVolume::norm(2)),
            sink_name: Some(DEFAULT_SINK.to_owned()),
            buffer_attr: BufferAttr { target_length: u32::try_from(target).unwrap_or(u32::MAX), ..BufferAttr::default() },
            flags: StreamFlags { adjust_latency: true, ..StreamFlags::default() },
            ..PlaybackStreamParams::default()
        };
        let stream = block_on(client.create_playback_stream(params, source.as_playback_source())).map_err(|e| e.to_string())?;
        if let Ok(t) = block_on(stream.timing_info()) {
            latency.store(t.sink_usec, Ordering::Relaxed);
        }
        Ok((client, stream, latency))
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl Speakers for System {
    fn rate(&self, rate: u32) -> u32 {
        device::config().map_or(rate, |(_, c)| c.sample_rate())
    }

    fn open(&self, rate: u32, fill: Fill) -> Result<Box<dyn Any>, String> {
        device::open(rate, fill).map(|s| Box::new(s) as Box<dyn Any>)
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod device {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{Device, FromSample, I24, SampleFormat, SizedSample, Stream, SupportedStreamConfig};

    use crate::Fill;

    pub fn config() -> Result<(Device, SupportedStreamConfig), String> {
        let device = cpal::default_host().default_output_device().ok_or_else(|| "there is no sound output".to_owned())?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        Ok((device, config))
    }

    pub fn open(rate: u32, fill: Fill) -> Result<Stream, String> {
        let (device, config) = config()?;
        match config.sample_format() {
            SampleFormat::F32 => start::<f32>(&device, &config, rate, fill),
            SampleFormat::F64 => start::<f64>(&device, &config, rate, fill),
            SampleFormat::I16 => start::<i16>(&device, &config, rate, fill),
            SampleFormat::I24 => start::<I24>(&device, &config, rate, fill),
            SampleFormat::I32 => start::<i32>(&device, &config, rate, fill),
            SampleFormat::U8 => start::<u8>(&device, &config, rate, fill),
            SampleFormat::U16 => start::<u16>(&device, &config, rate, fill),
            other => Err(format!("the sound output takes {other} samples only")),
        }
    }

    fn start<T: SizedSample + FromSample<f32>>(device: &Device, config: &SupportedStreamConfig, rate: u32, mut fill: Fill) -> Result<Stream, String> {
        let mut config = config.config();
        config.sample_rate = rate;
        let channels = usize::from(config.channels).max(1);
        let mut block: Vec<[f32; 2]> = Vec::new();
        let data = move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let t = info.timestamp();
            let latency = t.playback.duration_since(t.callback).as_secs_f64();
            block.resize(out.len() / channels, [0.0; 2]);
            fill(&mut block, latency);
            for (to, [l, r]) in out.chunks_mut(channels).zip(&block) {
                for (c, to) in to.iter_mut().enumerate() {
                    *to = T::from_sample(match (channels, c) {
                        (1, _) => (l + r) / 2.0,
                        (_, 0) => *l,
                        (_, 1) => *r,
                        _ => 0.0,
                    });
                }
            }
        };
        let stream = device.build_output_stream(config, data, |e| log::warn!("sound output: {e}"), None).map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(stream)
    }
}

/// Other systems play videos without sound.
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
impl Speakers for System {
    fn rate(&self, rate: u32) -> u32 {
        rate
    }

    fn open(&self, _: u32, _: Fill) -> Result<Box<dyn Any>, String> {
        Err("sound is not supported on this system".to_owned())
    }
}
