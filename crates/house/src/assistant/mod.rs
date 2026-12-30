//! Someone holds the knob and talks. What they say goes to OpenAI as it's said,
//! and what comes back is either something to do or an answer, which a speaker
//! says. The microphone is only on from when they hold it to when they're done
//! talking.

mod errands;
mod names;
mod speech;

pub use errands::{Brief, Errand, Outcome, brief, run as carry_out};
pub use names::pick;
pub use speech::{ANSWER, Speech, answer};

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::future::pending;

use embassy_futures::select::{Either, Either4, select, select4};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use embedded_io_async::{Read, Write};
use shell::{Event, Source};

use crate::boxed::boxed;
use crate::departures::Board;
use crate::link::{Asked, News, asked_aloud, louder, run_errand, tell};
use crate::net::{Conversation, Net, Trouble};
use crate::place::Town;
use crate::socket::Socket;
use crate::spotify::Desk;
use crate::{Key, Memory, base64, json};
use errands::part;

const HOST: &str = "api.openai.com";
const PATH: &str = "/v1/realtime?model=gpt-realtime-2.1-mini";
/// Samples per second, both ways. It takes no other.
pub const RATE: usize = 24_000;
/// 16 bits each.
const SECOND: usize = RATE * 2;
/// How much of what's heard goes out at once, at least and at most: a tenth of
/// a second, or more to catch up.
const PIECE: (usize, usize) = (SECOND / 10, SECOND / 2);
/// How long until someone says something, and how long that can take.
const SHY: Duration = Duration::from_secs(8);
const CHATTY: Duration = Duration::from_secs(30);
/// The interface gives up a little sooner.
const THINKS: Duration = Duration::from_secs(25);
/// It can look something up, and again if that wasn't it.
const ROUNDS: usize = 4;
/// They may still be talking about the same thing then.
const SAME_TALK: Duration = Duration::from_secs(120);
/// As much as the interface shows of what's being said.
const SHOWN: usize = 150;

const MANNERS: &str = "You are the voice of a small round knob at someone's home. \
    Answer in the language of the question itself, wherever they live, in one short sentence of at most 90 characters, or two if it takes that. \
    It is read out and shown on a tiny screen: plain words, no lists, no links, no emoji. \
    When a function does what they want, call it right away and say nothing, not even that you will. Call several if they want several things. \
    Use the names below exactly as they are written. \
    Never claim to have done something without calling a function for it. If there is none for something they want done, say you can't, and don't mention functions. \
    Answer questions about the world from what you know. \
    If you can't make out what they said, say that you didn't catch it, and do nothing. Only play something if they clearly asked for that. When it's clear what they want, don't ask for details: pick what's sensible. \
    When a function tells you something, answer from that. \
    This is how things are right now:\n";

/// The microphone.
#[allow(async_fn_in_trait)]
pub trait Ears {
    /// Hands over what it hears, `RATE` samples a second, for as long as this
    /// runs. Returns only if it can't.
    async fn listen(&self, hear: impl FnMut(&[i16]));
}

/// What the microphone has heard and hasn't been sent yet. It's on before
/// there's a connection, so nothing they say is lost to that.
#[derive(Default)]
struct Heard {
    samples: RefCell<Vec<u8>>,
    more: Signal<NoopRawMutex, ()>,
    /// They're done.
    over: Cell<bool>,
    off: Signal<NoopRawMutex, ()>,
}

impl Heard {
    fn take(&self, samples: &[i16]) {
        self.samples.borrow_mut().extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        self.more.signal(());
        louder(loudness(samples));
    }

    /// Enough of it to be worth sending.
    async fn piece(&self) -> Vec<u8> {
        loop {
            if self.over.get() {
                pending::<()>().await;
            }
            let mut all = self.samples.borrow_mut();
            if all.len() >= PIECE.0 {
                let some = all.len().min(PIECE.1);
                return all.drain(..some).collect();
            }
            drop(all);
            self.more.wait().await;
        }
    }

    fn end(&self) {
        self.over.set(true);
        self.off.signal(());
    }
}

/// The knob's microphone is a quiet one, and its silence isn't zero.
#[derive(Default)]
pub struct Tuning {
    /// What it is instead, in 4096ths.
    zero: Option<i32>,
}

impl Tuning {
    const LOUDER: i32 = 8;

    pub fn tune(&mut self, sample: i16) -> i16 {
        let sample = (sample as i32) << 12;
        let zero = self.zero.get_or_insert(sample);
        // Slower than the deepest voice.
        *zero += (sample - *zero) >> 8;
        ((((sample - *zero) >> 4) * Tuning::LOUDER) >> 8).clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}

/// 0 for a quiet room, 255 for someone who speaks up right next to it.
pub fn loudness(samples: &[i16]) -> u8 {
    let sum: u64 = samples.iter().map(|s| (*s as i64 * *s as i64) as u64).sum();
    let mean = (sum / samples.len().max(1) as u64).max(1);
    // Sixteenths of a doubling, which is close to how loud it seems.
    let whole = mean.ilog2();
    let log = whole * 16 + ((mean << 4 >> whole) as u32 & 15);
    ((log.saturating_sub(12 * 16) * 255) / (13 * 16)).min(255) as u8
}

/// The end of a text, from the start of a word.
fn end_of(text: &str) -> &str {
    let Some(at) = text.len().checked_sub(SHOWN).filter(|at| *at > 0) else { return text };
    text.char_indices().find(|(i, c)| *i >= at && *c == ' ').map_or(text, |(i, _)| &text[i + 1..])
}

/// Why it has no answer, for them to read.
type Why = &'static str;

/// Who to ask about what isn't on the knob itself.
#[derive(Clone, Copy)]
pub struct Others<'a> {
    pub desk: &'a Desk,
    pub board: &'a Board,
    pub town: &'a Town,
}

/// What was said last, by them and to them.
struct Before {
    at: Instant,
    words: String,
    reply: String,
}

struct Talk<'a, N, R> {
    net: &'a N,
    others: Others<'a>,
    random: &'a R,
    key: &'a str,
    brief: &'a Brief,
    before: &'a RefCell<Option<Before>>,
    heard: &'a Heard,
    /// They tapped: that was all.
    enough: &'a Signal<NoopRawMutex, ()>,
    result: Result<(), Why>,
}

impl<N: Net, R: Fn() -> u32> Conversation for Talk<'_, N, R> {
    async fn over<T: Read + Write>(&mut self, io: &mut T) -> Result<(), Trouble> {
        let key = format!("Bearer {}", self.key);
        self.result = match Socket::open(io, HOST, PATH, &[("Authorization", &key)], self.random).await? {
            Ok(mut line) => self.converse(&mut line).await?,
            Err(status) => {
                log::info!("assistant: OpenAI says {status}");
                Err(match status {
                    401 | 403 => "OpenAI doesn’t take the key",
                    429 => "OpenAI is out of credit",
                    _ => "OpenAI can’t help right now",
                })
            }
        };
        Ok(())
    }
}

impl<N: Net, R: Fn() -> u32> Talk<'_, N, R> {
    async fn converse<T: Read + Write>(&self, line: &mut Socket<'_, T, &R>) -> Result<Result<(), Why>, Trouble> {
        line.say(&self.opening()).await?;
        let mut until = Instant::now() + SHY;
        let mut words = String::new();
        let mut answer = String::new();
        // "Sure, let me do that", when it's about to do it. Nobody has to hear that.
        let mut preamble = false;
        let mut rounds = 0;
        loop {
            let event = match select4(line.hear(), self.heard.piece(), self.enough.wait(), Timer::at(until)).await {
                Either4::First(event) => event?,
                Either4::Second(piece) => {
                    line.say(&format!("{{\"type\":\"input_audio_buffer.append\",\"audio\":\"{}\"}}", base64::encode(&piece))).await?;
                    continue;
                }
                Either4::Third(()) | Either4::Fourth(()) if !self.heard.over.get() && !words.is_empty() => {
                    self.heard.end();
                    until = Instant::now() + THINKS;
                    line.say("{\"type\":\"input_audio_buffer.commit\"}").await?;
                    line.say("{\"type\":\"response.create\"}").await?;
                    continue;
                }
                Either4::Third(()) => continue,
                Either4::Fourth(()) if self.heard.over.get() => return Ok(Err("No answer. Try again")),
                Either4::Fourth(()) => return Ok(Err("I didn’t hear anything")),
            };
            let own = |name| json::own(&event, name).and_then(json::plain).unwrap_or_default();
            let kind = own("type");
            match kind.as_str() {
                "input_audio_buffer.speech_started" => until = Instant::now() + CHATTY,
                "input_audio_buffer.speech_stopped" => {
                    self.heard.end();
                    until = Instant::now() + THINKS;
                    tell(Event::Listened).await;
                }
                "conversation.item.input_audio_transcription.delta" => {
                    words += &own("delta");
                    tell(News::Heard(end_of(words.trim()).into())).await;
                }
                "conversation.item.input_audio_transcription.completed" => {
                    words = own("transcript");
                    tell(News::Heard(end_of(words.trim()).into())).await;
                }
                "response.created" => {
                    answer.clear();
                    speech::start();
                }
                "response.output_item.added" => {
                    let phase = json::own(&event, "item").and_then(|item| json::own(item, "phase"));
                    preamble = phase == Some("\"commentary\"");
                }
                _ if preamble && kind.ends_with(".delta") => {}
                "response.output_audio.delta" => {
                    let mut sound = Vec::new();
                    base64::decode(json::own(&event, "delta").unwrap_or_default().trim_matches('"'), &mut sound);
                    if speech::add(sound) {
                        tell(News::Say).await;
                    }
                }
                "response.output_audio_transcript.delta" | "response.output_text.delta" => {
                    answer += &own("delta");
                    tell(News::Reply(answer.trim().into())).await;
                }
                "response.done" => {
                    let calls = match calls(&event) {
                        Ok(calls) => calls,
                        Err(why) => return Ok(Err(why)),
                    };
                    speech::end();
                    if calls.is_empty() {
                        let answer = answer.trim();
                        if answer.is_empty() {
                            return Ok(Err("Sorry, I missed that"));
                        }
                        self.keep(words, answer.into());
                        return Ok(Ok(()));
                    }
                    rounds += 1;
                    let Some(more) = self.see_to(&words, &calls).await else { return Ok(Ok(())) };
                    if rounds == ROUNDS {
                        return Ok(Err("I couldn’t work that out"));
                    }
                    for one in more {
                        line.say(&one).await?;
                    }
                    line.say("{\"type\":\"response.create\"}").await?;
                    until = Instant::now() + THINKS;
                }
                "error" => {
                    let code = json::text(&event, "code").unwrap_or_default();
                    log::info!("assistant: {code} {}", json::text(&event, "message").unwrap_or_default());
                    match code.as_str() {
                        // They tapped just when it had noticed by itself.
                        "input_audio_buffer_commit_empty" | "conversation_already_has_active_response" => {}
                        "insufficient_quota" => return Ok(Err("OpenAI is out of credit")),
                        _ => return Ok(Err("OpenAI can’t help right now")),
                    }
                }
                _ => {}
            }
        }
    }

    /// How it's to behave, and what it knows and can do.
    fn opening(&self) -> String {
        let mut about = String::from(MANNERS) + &self.brief.about;
        for (what, names) in [
            ("Playlists", self.others.desk.titles()),
            ("Podcasts they follow", self.others.desk.podcasts()),
            ("Stops to leave from", self.others.board.names()),
        ] {
            if !names.is_empty() {
                about += &format!("{what}: {}.\n", names.join("; "));
            }
        }
        if let Some(b) = self.before.borrow().as_ref().filter(|b| b.at.elapsed() < SAME_TALK) {
            about += &format!("A moment ago they said “{}”, and your reply was “{}”.\n", b.words, b.reply);
        }
        let ahead = self.others.town.ahead();
        about += &if ahead.is_empty() { "You don't know what the weather will be like.".into() } else { format!("The forecast: {ahead}") };
        format!(
            "{{\"type\":\"session.update\",\"session\":{{\"type\":\"realtime\",\"output_modalities\":[\"{}\"],\"instructions\":{},\
             \"audio\":{{\"input\":{{\"format\":{{\"type\":\"audio/pcm\",\"rate\":{RATE}}},\"noise_reduction\":{{\"type\":\"far_field\"}},\
             \"transcription\":{{\"model\":\"gpt-realtime-whisper\"}},\"turn_detection\":{{\"type\":\"semantic_vad\",\"eagerness\":\"high\"}}}},\
             \"output\":{{\"format\":{{\"type\":\"audio/pcm\",\"rate\":{RATE}}},\"voice\":\"cedar\"}}}},\"tools\":{}}}}}",
            if self.brief.aloud { "audio" } else { "text" },
            json::quoted(&about),
            self.brief.tools
        )
    }

    fn keep(&self, words: String, reply: String) {
        *self.before.borrow_mut() = Some(Before { at: Instant::now(), words, reply });
    }

    /// Does what it called for. If there's more to say about any of it, this is
    /// what the assistant has to know for that.
    async fn see_to(&self, words: &str, calls: &[Call]) -> Option<Vec<String>> {
        let (mut done, mut told, mut all) = (Vec::new(), false, Vec::new());
        for call in calls {
            log::info!("assistant: {}", call.name);
            let output = match self.errand(call).await {
                Outcome::Done(text) => {
                    done.push(text.clone());
                    text
                }
                Outcome::Told(text) => {
                    told = true;
                    text
                }
            };
            all.push(format!(
                "{{\"type\":\"conversation.item.create\",\"item\":{{\"type\":\"function_call_output\",\"call_id\":{},\"output\":{}}}}}",
                json::quoted(&call.id),
                json::quoted(&output)
            ));
        }
        if told {
            return Some(all);
        }
        let done = done.join(". ");
        tell(News::Reply(done.clone())).await;
        self.keep(words.into(), done);
        None
    }

    async fn errand(&self, call: &Call) -> Outcome {
        let part = |name| part(&call.with, name);
        let found = match call.name.as_str() {
            "next_departures" => return Outcome::Told(self.others.board.soon(self.net, &part("stop")).await),
            "play_music" => self.others.desk.find(self.net, &part("search"), &part("kind")).await.map(|f| (Source::Spotify, f)),
            "play_podcast" => self.others.desk.find_podcast(&part("name")).map(|f| (Source::Podcast, f)),
            _ => return run_errand(Errand::Tool { name: call.name.clone(), with: call.with.clone() }).await,
        };
        match found {
            Ok((source, found)) => run_errand(Errand::Play { id: found.id, source, title: found.title, by: found.by }).await,
            Err(why) => Outcome::Told(why.into()),
        }
    }
}

struct Call {
    id: String,
    name: String,
    /// JSON.
    with: String,
}

/// What an answer calls for.
fn calls(event: &str) -> Result<Vec<Call>, Why> {
    let response = json::own(event, "response").unwrap_or_default();
    if json::own(response, "status").and_then(json::plain).as_deref() == Some("failed") {
        let code = json::text(json::own(response, "status_details").unwrap_or_default(), "code").unwrap_or_default();
        log::info!("assistant: {code}");
        return Err(if code == "insufficient_quota" { "OpenAI is out of credit" } else { "OpenAI can’t help right now" });
    }
    let call = |item| {
        let own = |name| json::own(item, name).and_then(json::plain);
        own("type").filter(|kind| kind == "function_call")?;
        Some(Call { id: own("call_id")?, name: own("name")?, with: own("arguments")? })
    };
    Ok(json::items(json::own(response, "output").unwrap_or("[]")).filter_map(call).collect())
}

/// What becomes of it when they do something meanwhile: perhaps they ask again.
async fn heed(enough: &Signal<NoopRawMutex, ()>) -> Option<Brief> {
    loop {
        match asked_aloud().await {
            Asked::Answer => enough.signal(()),
            Asked::Forget => return None,
            Asked::Listen(brief) => return Some(brief),
        }
    }
}

pub async fn run<N: Net>(net: &N, memory: impl Memory, ears: &impl Ears, others: Others<'_>, random: impl Fn() -> u32) -> ! {
    let mut next = None;
    let before = RefCell::new(None);
    loop {
        let brief = match next.take() {
            Some(brief) => brief,
            None => match asked_aloud().await {
                Asked::Listen(brief) => brief,
                _ => continue,
            },
        };
        speech::start();
        let Some(key) = memory.get(Key::Openai).filter(|key| !key.is_empty()) else {
            tell(Event::Failed("Add an OpenAI key on the web")).await;
            continue;
        };
        let (heard, enough) = (Heard::default(), Signal::new());
        let microphone = async {
            if let Either::First(()) = select(ears.listen(|samples| heard.take(samples)), heard.off.wait()).await {
                return;
            }
            pending().await
        };
        let talk = boxed(|| async {
            let mut talk = Talk { net, others, random: &random, key: &key, brief: &brief, before: &before, heard: &heard, enough: &enough, result: Ok(()) };
            match net.stay(HOST, &mut talk).await {
                Ok(()) => talk.result,
                Err(trouble) => {
                    log::info!("assistant: {trouble:?}");
                    Err("Can’t reach OpenAI")
                }
            }
        });
        let result = select(select(talk, microphone), heed(&enough)).await;
        // Whoever still waits for more of it would wait forever.
        speech::end();
        let result = match result {
            Either::First(Either::First(result)) => result,
            Either::First(Either::Second(())) => Err("The microphone doesn’t work"),
            Either::Second(again) => {
                next = again;
                continue;
            }
        };
        if let Err(why) = result {
            tell(Event::Failed(why)).await;
        }
    }
}
