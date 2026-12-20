//! What the phone hears of the PC during a session: the PC's own sound (what its speakers play)
//! or its microphone, as Opus (48 kHz stereo, 20 ms packets) pulled from an `appsink`. The phone
//! decodes it with MediaCodec and plays it as it comes.
//!
//! And the other way, push to talk: while the phone's Talk button is held, its microphone comes
//! as Opus (48 kHz mono, bare packets with no Ogg headers) and plays on the PC's speakers
//! ([`Voice`]).

use gstreamer as gst;
use gst::prelude::*;

type Result<T> = std::result::Result<T, String>;

/// Which sound goes to the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audio {
    Off,
    /// What the PC's speakers play.
    Sound,
    /// The PC's default microphone.
    Mic,
}

impl Audio {
    pub fn parse(s: &str) -> Audio {
        match s {
            "sound" => Audio::Sound,
            "mic" => Audio::Mic,
            _ => Audio::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Audio::Off => "off",
            Audio::Sound => "sound",
            Audio::Mic => "mic",
        }
    }
}

pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// The samples the decoder drops at the start (opusenc's look-ahead at 48 kHz).
pub const PRE_SKIP: u32 = 312;

/// The pipeline as a `gst-launch` description; None for `Off`.
pub fn description(which: Audio, kbps: u32) -> Option<String> {
    let source = match which {
        Audio::Off => return None,
        Audio::Sound => "pulsesrc device=\"@DEFAULT_MONITOR@\"",
        Audio::Mic => "pulsesrc device=\"@DEFAULT_SOURCE@\"",
    };
    Some(format!(
        "{source} buffer-time=100000 latency-time=20000 ! queue max-size-buffers=0 max-size-bytes=0 max-size-time=200000000 leaky=downstream ! audioconvert ! audioresample ! audio/x-raw,rate={RATE},channels={CHANNELS} ! opusenc bitrate={} frame-size=20 ! appsink name=a sync=false max-buffers=50 drop=true",
        kbps.clamp(16, 256) * 1000
    ))
}

pub struct Capture {
    pipeline: gst::Pipeline,
    sink: gst::Element,
}

impl Capture {
    pub fn start(which: Audio, kbps: u32) -> Result<Capture> {
        let text = description(which, kbps).ok_or("No sound was asked for.")?;
        gst::init().map_err(|e| e.to_string())?;
        let pipeline = gst::parse_launch(&text).map_err(|e| format!("Couldn't open the PC's sound: {e}"))?.downcast::<gst::Pipeline>().map_err(|_| "Couldn't open the PC's sound.".to_string())?;
        let sink = pipeline.by_name("a").ok_or("The sound has no output.")?;
        pipeline.set_state(gst::State::Playing).map_err(|e| format!("Couldn't start the PC's sound: {e}"))?;
        Ok(Capture { pipeline, sink })
    }

    /// The next Opus packet, waiting up to `wait_ms`.
    pub fn pull(&self, wait_ms: u64) -> Result<Option<Vec<u8>>> {
        let sample = self.sink.emit_by_name::<Option<gst::Sample>>("try-pull-sample", &[&(wait_ms * gst::ClockTime::MSECOND.nseconds())]);
        let Some(sample) = sample else {
            if let Some(bus) = self.pipeline.bus() {
                if let Some(msg) = bus.pop_filtered(&[gst::MessageType::Error]) {
                    if let gst::MessageView::Error(e) = msg.view() {
                        return Err(format!("The PC's sound stopped: {}", e.error()));
                    }
                }
            }
            return Ok(None);
        };
        let Some(buffer) = sample.buffer() else { return Ok(None) };
        let Ok(map) = buffer.map_readable() else { return Ok(None) };
        Ok(Some(map.as_slice().to_vec()))
    }

    /// Stops it (also what dropping it does).
    pub fn stop(self) {}
}

impl Drop for Capture {
    /// Tearing a pipeline down can block (a camera that doesn't let go): that happens on a
    /// thread of its own, so the session never waits on it.
    fn drop(&mut self) {
        let pipeline = self.pipeline.clone();
        let _ = std::thread::Builder::new().name("remote-gst-stop".into()).spawn(move || {
            let _ = pipeline.set_state(gst::State::Null);
        });
    }
}

/// The phone's voice: 48 kHz mono Opus packets, as MediaCodec's encoder makes them.
pub const VOICE_RATE: u32 = 48_000;
pub const VOICE_CHANNELS: u32 = 1;

/// The speakers' pipeline for the phone's voice, as a `gst-launch` description. Bare Opus packets
/// decode with family-0 caps (no OpusHead needed); anything queued past 200 ms is dropped, so the
/// voice can't fall behind.
pub fn voice_description(sink: &str) -> String {
    format!(
        "appsrc name=v is-live=true format=time do-timestamp=true block=false max-bytes=16000 leaky-type=downstream \
         caps=\"audio/x-opus,rate={VOICE_RATE},channels={VOICE_CHANNELS},channel-mapping-family=0\" \
         ! queue max-size-time=200000000 max-size-buffers=0 max-size-bytes=0 leaky=downstream ! opusdec plc=true \
         ! audioconvert ! audioresample ! {sink}"
    )
}

/// The phone's voice on the PC's speakers, for as long as Talk is held.
pub struct Voice {
    pipeline: gst::Pipeline,
    src: gst::Element,
}

impl Voice {
    pub fn start() -> Result<Voice> {
        Voice::start_into("autoaudiosink sync=false")
    }

    pub fn start_into(sink: &str) -> Result<Voice> {
        gst::init().map_err(|e| e.to_string())?;
        let pipeline = gst::parse_launch(&voice_description(sink))
            .map_err(|e| format!("Couldn't play the phone's voice: {e}"))?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "Couldn't play the phone's voice.".to_string())?;
        let src = pipeline.by_name("v").ok_or("The voice has no input.")?;
        pipeline.set_state(gst::State::Playing).map_err(|e| format!("The speakers didn't start: {e}"))?;
        Ok(Voice { pipeline, src })
    }

    /// One Opus packet from the phone.
    pub fn play(&self, packet: &[u8]) {
        if packet.is_empty() {
            return;
        }
        let buffer = gst::Buffer::from_slice(packet.to_vec());
        let _ = self.src.emit_by_name::<gst::FlowReturn>("push-buffer", &[&buffer]);
    }

    #[cfg(test)]
    pub fn element(&self, name: &str) -> Option<gst::Element> {
        self.pipeline.by_name(name)
    }

    /// An error the pipeline reported since the last look, if any.
    pub fn error(&self) -> Option<String> {
        let msg = self.pipeline.bus()?.pop_filtered(&[gst::MessageType::Error])?;
        match msg.view() {
            gst::MessageView::Error(e) => Some(format!("The phone's voice stopped: {}", e.error())),
            _ => None,
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        let pipeline = self.pipeline.clone();
        let _ = std::thread::Builder::new().name("remote-gst-stop".into()).spawn(move || {
            let _ = pipeline.set_state(gst::State::Null);
        });
    }
}
