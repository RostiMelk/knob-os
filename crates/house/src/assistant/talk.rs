//! One question and what comes of it, over a connection to OpenAI.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use embassy_futures::select::{Either4, select4};
use embassy_time::{Duration, Instant, Timer};
use embedded_io_async::{Read, Write};
use shell::{Event, Source};

use super::errands::{Errand, Outcome, part};
use super::{Others, RATE, Turn, Why, speech};
use crate::link::{News, run_errand, tell};
use crate::net::{Net, Trouble};
use crate::socket::Socket;
use crate::{base64, json};

/// How long until someone says something, and how long that can take.
const SHY: Duration = Duration::from_secs(8);
const CHATTY: Duration = Duration::from_secs(30);
/// How long a connection that has been there for a while can keep quiet before
/// it's taken for dead.
const PROVES: Duration = Duration::from_millis(2500);
/// What they say last still has to come out of the microphone.
const TAIL: Duration = Duration::from_millis(100);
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

/// The end of a text, from the start of a word.
fn end_of(text: &str) -> &str {
    let Some(at) = text.len().checked_sub(SHOWN).filter(|at| *at > 0) else { return text };
    text.char_indices().find(|(i, c)| *i >= at && *c == ' ').map_or(text, |(i, _)| &text[i + 1..])
}

/// What OpenAI remembers of what was said before.
#[derive(Default)]
pub(super) struct Before {
    /// What it calls each part of that.
    items: RefCell<Vec<String>>,
    last: Cell<Option<Instant>>,
}

impl Before {
    pub fn note(&self, event: &str) {
        if json::own(event, "type") == Some("\"conversation.item.added\"")
            && let Some(id) = json::own(event, "item").and_then(|item| json::own(item, "id")).and_then(json::plain)
        {
            self.items.borrow_mut().push(id);
        }
    }

    /// The next thing they say may be about the last one, for a while.
    pub fn rest(&self) {
        self.last.set(Some(Instant::now()));
    }

    /// What it should forget by now.
    fn stale(&self) -> Vec<String> {
        match self.last.get() {
            Some(last) if last.elapsed() > SAME_TALK => self.items.take(),
            _ => Vec::new(),
        }
    }
}

pub(super) struct Talk<'a, N> {
    pub net: &'a N,
    pub others: Others<'a>,
    pub before: &'a Before,
    pub turn: &'a Turn,
}

impl<N: Net> Talk<'_, N> {
    /// If `old`, the connection may have died since anyone last heard of it.
    pub async fn over<T: Read + Write>(&self, line: &mut Socket<'_, T, impl Fn() -> u32>, old: bool) -> Result<Result<(), Why>, Trouble> {
        let Turn { heard, enough, .. } = self.turn;
        for id in self.before.stale() {
            line.say(&format!("{{\"type\":\"conversation.item.delete\",\"item_id\":{}}}", json::quoted(&id))).await?;
        }
        line.say("{\"type\":\"input_audio_buffer.clear\"}").await?;
        line.say(&self.opening()).await?;
        let mut proven = !old;
        let mut until = Instant::now() + if old { PROVES } else { SHY };
        let mut talks = false;
        let mut words = String::new();
        let mut answer = String::new();
        // "Sure, let me do that", when it's about to do it. Nobody has to hear that.
        let mut preamble = false;
        let mut rounds = 0;
        loop {
            let event = match select4(line.hear(), heard.piece(), enough.wait(), Timer::at(until)).await {
                Either4::First(event) => event?,
                Either4::Second(piece) => {
                    line.say(&append(&piece)).await?;
                    continue;
                }
                Either4::Third(()) | Either4::Fourth(()) if !heard.is_over() && talks => {
                    Timer::after(TAIL).await;
                    heard.end();
                    while let Some(piece) = heard.next(1) {
                        line.say(&append(&piece)).await?;
                    }
                    until = Instant::now() + THINKS;
                    // Or it notices the silence as well, and starts over.
                    line.say("{\"type\":\"session.update\",\"session\":{\"type\":\"realtime\",\"audio\":{\"input\":{\"turn_detection\":null}}}}").await?;
                    line.say("{\"type\":\"input_audio_buffer.commit\"}").await?;
                    line.say("{\"type\":\"response.create\"}").await?;
                    tell(Event::Listened).await;
                    continue;
                }
                Either4::Third(()) => continue,
                Either4::Fourth(()) if !proven => return Err(Trouble::Slow),
                Either4::Fourth(()) if heard.is_over() => return Ok(Err("No answer. Try again")),
                Either4::Fourth(()) => return Ok(Err("I didn’t hear anything")),
            };
            if !proven {
                proven = true;
                until = Instant::now() + SHY;
            }
            heard.arrives();
            self.before.note(&event);
            let own = |name| json::own(&event, name).and_then(json::plain).unwrap_or_default();
            let kind = own("type");
            match kind.as_str() {
                "input_audio_buffer.speech_started" => (talks, until) = (true, Instant::now() + CHATTY),
                "input_audio_buffer.speech_stopped" => {
                    heard.end();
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
                    let speaks = json::own(&event, "item").and_then(|item| json::own(item, "type")) == Some("\"message\"");
                    // By the time a speaker asks for it, there's something to hear.
                    if speaks && !preamble && self.turn.brief.aloud && speech::announce() {
                        tell(News::Say).await;
                    }
                }
                _ if preamble && kind.ends_with(".delta") => {}
                "response.output_audio.delta" => {
                    let mut sound = Vec::new();
                    base64::decode(json::own(&event, "delta").unwrap_or_default().trim_matches('"'), &mut sound);
                    speech::add(sound);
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
                        return Ok(if answer.trim().is_empty() { Err("Sorry, I missed that") } else { Ok(()) });
                    }
                    rounds += 1;
                    let (outputs, told) = self.see_to(&calls).await;
                    for one in outputs {
                        line.say(&one).await?;
                    }
                    if !told {
                        return Ok(Ok(()));
                    }
                    if rounds == ROUNDS {
                        return Ok(Err("I couldn’t work that out"));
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
        let mut about = String::from(MANNERS) + &self.turn.brief.about;
        for (what, names) in [
            ("Playlists", self.others.desk.titles()),
            ("Podcasts they follow", self.others.desk.podcasts()),
            ("Stops to leave from", self.others.board.names()),
        ] {
            if !names.is_empty() {
                about += &format!("{what}: {}.\n", names.join("; "));
            }
        }
        let ahead = self.others.town.ahead();
        about += &if ahead.is_empty() { "You don't know what the weather will be like.".into() } else { format!("The forecast: {ahead}") };
        format!(
            "{{\"type\":\"session.update\",\"session\":{{\"type\":\"realtime\",\"output_modalities\":[\"{}\"],\"instructions\":{},\
             \"audio\":{{\"input\":{{\"format\":{{\"type\":\"audio/pcm\",\"rate\":{RATE}}},\"noise_reduction\":{{\"type\":\"far_field\"}},\
             \"transcription\":{{\"model\":\"gpt-realtime-whisper\"}},\"turn_detection\":{{\"type\":\"semantic_vad\",\"eagerness\":\"high\"}}}},\
             \"output\":{{\"format\":{{\"type\":\"audio/pcm\",\"rate\":{RATE}}},\"voice\":\"cedar\"}}}},\"tools\":{}}}}}",
            if self.turn.brief.aloud { "audio" } else { "text" },
            json::quoted(&about),
            self.turn.brief.tools
        )
    }

    /// Does what it called for, and gives back what came of each, for the
    /// assistant to know. Says whether there's more to say about any of it.
    async fn see_to(&self, calls: &[Call]) -> (Vec<String>, bool) {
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
        if !told {
            tell(News::Reply(done.join(". "))).await;
        }
        (all, told)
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

fn append(sound: &[u8]) -> String {
    format!("{{\"type\":\"input_audio_buffer.append\",\"audio\":\"{}\"}}", base64::encode(sound))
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
