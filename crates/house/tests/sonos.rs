#[allow(dead_code)]
mod common;

use common::{ALBUM, FROM_THE_THIRD, Household, EPISODE, LIKED_SONGS, Notes, PLAYLIST, Try, speaker};
use embassy_futures::block_on;
use house::link::{Front, News, outdated};
use house::sonos::{self, Now, station_uri};
use house::xml::escape;
use house::{Key, Memory};
use shell::assets::STATIONS;
use shell::knob::Host;
use shell::{Event, Modules, Order, Shell, Sound, Source, State};

fn in_kitchen() -> Notes {
    let notes = Notes::default();
    notes.set(Key::Room, "K1");
    notes
}

fn rooms(news: &[News]) -> Option<(Vec<String>, u8)> {
    news.iter().rev().find_map(|n| if let News::Rooms(names, bits) = n { Some((names.clone(), *bits)) } else { None })
}

fn state(news: &[News]) -> Option<State> {
    news.iter().rev().find_map(|n| match n {
        News::Plain(Event::State(s)) | News::Track { state: s, .. } => Some(*s),
        _ => None,
    })
}

fn track(news: &[News]) -> Option<(Source, String, String)> {
    news.iter().rev().find_map(|n| match n {
        News::Track { source, title, by, .. } => Some((*source, title.clone(), by.clone())),
        _ => None,
    })
}

fn volume(news: &[News]) -> Option<u8> {
    news.iter().rev().find_map(|n| if let News::Plain(Event::Volume(v)) = n { Some(*v) } else { None })
}

fn song(title: &str, by: &str) -> String {
    format!(
        "<DIDL-Lite><item><upnp:albumArtURI>/getaa?s=1&amp;u=x</upnp:albumArtURI><dc:title>{}</dc:title>\
         <dc:creator>{}</dc:creator></item></DIDL-Lite>",
        escape(title),
        escape(by)
    )
}

const SPOTIFY: &str = "x-sonos-vli:K1:2,spotify:abc";

#[test]
fn finds_the_rooms_and_who_plays_together() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let news = Try::new(&home, &notes).wait(0);
    // By name, and without the other half of the pair.
    assert_eq!(rooms(&news).unwrap(), (vec!["Bathroom".into(), "Kitchen".into(), "Office".into()], 0b011));
}

#[test]
fn starts_with_the_radio_s_speaker() {
    let (home, notes) = (Household::usual(), Notes::default());
    notes.set(Key::Speaker, "10.0.0.4");
    assert_eq!(rooms(&Try::new(&home, &notes).wait(0)).unwrap().1, 0b100);
    assert_eq!(notes.get(Key::Room).unwrap(), "O1");
}

#[test]
fn doesn_t_pick_among_several_by_itself() {
    let (home, notes) = (Household::usual(), Notes::default());
    let mut t = Try::new(&home, &notes);
    assert_eq!(rooms(&t.wait(0)).unwrap().1, 0);
    assert!(notes.get(Key::Room).is_none());
    // Until it's asked to play.
    t.perform(Order::PlayStation(2));
    assert_eq!(t.asked().last().unwrap(), "Kitchen Play");
}

#[test]
fn an_only_speaker_needs_no_choosing() {
    let (home, notes) = (Household::default(), Notes::default());
    home.speakers.borrow_mut().push(speaker("O1", "Office", "O1"));
    assert_eq!(rooms(&Try::new(&home, &notes).wait(0)).unwrap(), (vec!["Office".into()], 1));
}

#[test]
fn a_room_in_a_group_plays_through_its_lead() {
    let (home, notes) = (Household::usual(), Notes::default());
    notes.set(Key::Room, "B1");
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(2));
    let bare = STATIONS[2].url.strip_prefix("https://").unwrap();
    assert_eq!(t.asked(), [format!("Kitchen SetAVTransportURI x-rincon-mp3radio://{bare}"), "Kitchen Play".into()]);
    let news = t.wait(1_000);
    assert_eq!(track(&news).unwrap().0, Source::Station(2));
    assert_eq!(state(&news), Some(State::Playing));
}

#[test]
fn a_song_is_told_with_its_names() {
    let (home, notes) = (Household::usual(), in_kitchen());
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.player, k.uri, k.about) = ("PLAYING", SPOTIFY.into(), song("Salt & Pepper", "Åse"));
    }
    let mut t = Try::new(&home, &notes);
    let news = t.wait(0);
    assert_eq!(track(&news).unwrap(), (Source::Spotify, "Salt & Pepper".into(), "Åse".into()));
    assert_eq!(t.sonos.wanted().unwrap(), "http://10.0.0.1:1400/getaa?s=1&u=x");
}

#[test]
fn a_song_is_told_with_how_far_it_is_and_a_station_is_not() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let along = |news: &[News]| news.iter().rev().find_map(|n| if let News::Plain(Event::Along { at, of }) = n { Some((*at, *of)) } else { None });
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.player, k.uri, k.about, k.at) = ("PLAYING", SPOTIFY.into(), song("Salt & Pepper", "Åse"), (61, 200));
    }
    let mut t = Try::new(&home, &notes);
    assert_eq!(along(&t.wait(0)), Some((61, 200)));
    t.perform(Order::PlayStation(2));
    t.wait(1_000);
    assert_eq!(along(&t.wait(5_000)), None);
}

#[test]
fn a_player_paused_on_nothing_has_stopped() {
    let (home, notes) = (Household::usual(), in_kitchen());
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.player, k.uri) = ("PAUSED_PLAYBACK", SPOTIFY.into());
    }
    let news = Try::new(&home, &notes).wait(5_000);
    assert_eq!(state(&news), Some(State::Stopped));
    assert!(track(&news).is_none());
}

#[test]
fn a_station_fades_out_and_keeps_its_volume() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    t.wait(1_000);
    t.asked();
    t.perform(Order::Pause);
    let (mut news, mut asked) = (vec![], vec![]);
    while !asked.iter().any(|a| a == "Kitchen Stop") {
        news.extend(t.wait(100));
        asked.extend(t.asked());
    }
    let levels: Vec<u8> =
        asked.iter().filter_map(|a| a.strip_prefix("Kitchen SetGroupVolume ")?.parse().ok()).collect();
    assert!(levels.len() > 8, "in small steps");
    assert!( levels[..levels.len() - 1].is_sorted_by(|a, b| a >= b));
    assert_eq!(levels.last(), Some(&20));
    assert_eq!(asked[asked.len() - 2], "Kitchen Stop");
    // It isn't shown going down, nor as still playing.
    assert!(volume(&news).is_none() && state(&news).is_none());
    assert_eq!(state(&t.wait(2_000)), Some(State::Paused));
}

#[test]
fn a_sound_to_sleep_to_comes_from_the_knob_and_fades_out_like_a_station() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(100);
    t.asked();
    t.perform(Order::PlaySound { sound: Sound::Waves, minutes: 60 });
    let asked = t.asked();
    assert!(asked[0].starts_with("Kitchen SetAVTransportURI http://") && asked[0].ends_with("/ambiance/waves-60.mp3"), "{asked:?}");
    assert_eq!(asked[1], "Kitchen Play");
    let news = t.wait(2_000);
    assert_eq!(track(&news), Some((Source::Sound(Sound::Waves), "Waves".into(), "".into())));
    t.perform(Order::Pause);
    t.asked();
    t.wait(500);
    assert!(t.asked().iter().any(|a| a.contains("SetGroupVolume")));
}

#[test]
fn playing_again_calls_the_fade_off() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    t.wait(1_000);
    t.perform(Order::Pause);
    t.wait(500);
    t.asked();
    t.perform(Order::Resume);
    assert_eq!(t.asked(), ["Kitchen SetGroupVolume 20", "Kitchen Play"]);
    t.wait(3_000);
    assert!(!t.asked().iter().any(|a| a.contains("Stop")));
}

#[test]
fn a_song_just_pauses() {
    let (home, notes) = (Household::usual(), in_kitchen());
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.player, k.uri, k.about) = ("PLAYING", SPOTIFY.into(), song("One", "Two"));
    }
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Pause);
    assert_eq!(t.asked(), ["Kitchen Pause"]);
    assert_eq!(state(&t.wait(1_000)), Some(State::Paused));
}

#[test]
fn turning_isn_t_undone_by_what_the_speaker_said_before() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    assert_eq!(volume(&t.wait(0)), Some(20));
    t.perform(Order::Volume(30));
    t.perform(Order::Volume(32));
    assert_eq!(t.asked(), ["Kitchen SnapshotGroupVolume", "Kitchen SetGroupVolume 30", "Kitchen SetGroupVolume 32"]);
    home.speakers.borrow_mut()[0].volume = 25;
    assert!(volume(&t.wait(1_000)).is_none());
    assert_eq!(volume(&t.wait(3_000)), Some(25));
}

#[test]
fn a_room_joins_what_s_playing() {
    let (home, notes) = (Household::usual(), in_kitchen());
    home.speakers.borrow_mut()[0].player = "PLAYING";
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Group(0b111));
    assert_eq!(t.asked(), ["Office SetAVTransportURI x-rincon:K1"]);
    assert_eq!(rooms(&t.wait(2_000)).unwrap().1, 0b111);
}

#[test]
fn the_lead_can_leave_and_the_music_stays() {
    let (home, notes) = (Household::usual(), in_kitchen());
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.player, k.uri) = ("PLAYING", station_uri(STATIONS[1].url));
    }
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Group(0b001));
    assert_eq!(t.asked(), ["Kitchen BecomeCoordinatorOfStandaloneGroup"]);
    let news = t.wait(2_000);
    assert_eq!(rooms(&news).unwrap().1, 0b001);
    assert_eq!((track(&news).unwrap().0, state(&news)), (Source::Station(1), Some(State::Playing)));
    assert_eq!(notes.get(Key::Room).unwrap(), "B1");
}

#[test]
fn music_moves_to_another_room() {
    let (home, notes) = (Household::usual(), Notes::default());
    notes.set(Key::Room, "O1");
    home.speakers.borrow_mut()[3].player = "PLAYING";
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Group(0b001));
    assert_eq!(t.asked(), ["Bathroom SetAVTransportURI x-rincon:O1", "Office BecomeCoordinatorOfStandaloneGroup"]);
    assert_eq!(rooms(&t.wait(2_000)).unwrap().1, 0b001);
}

#[test]
fn going_to_another_room_in_silence_disturbs_nobody() {
    let (home, notes) = (Household::usual(), in_kitchen());
    home.speakers.borrow_mut()[3].player = "PLAYING";
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Group(0b100));
    assert!(t.asked().is_empty());
    assert_eq!(rooms(&t.wait(2_000)).unwrap().1, 0b100);
}

#[test]
fn the_timer_rings_on_every_speaker_in_a_group() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Ring);
    // Over the music, which nobody touches.
    assert_eq!(t.asked(), ["Bathroom clip", "Kitchen clip"]);
    t.perform(Order::Hush);
    assert_eq!(t.asked(), ["Bathroom hush", "Kitchen hush"]);
    assert!(!t.wait(0).iter().any(|n| matches!(n, News::Plain(Event::Unheard))));
}

#[test]
fn an_answer_is_only_for_who_asked() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    // Not in the bathroom, which plays the same.
    t.perform(Order::Say);
    assert_eq!(t.asked(), ["Kitchen clip"]);
    t.perform(Order::Hush);
    assert_eq!(t.asked(), ["Kitchen hush"]);
    // The words are on the screen, so nobody minds.
    home.speakers.borrow_mut().iter_mut().for_each(|s| s.takes_clips = false);
    t.perform(Order::Say);
    assert!(!t.wait(0).iter().any(|n| matches!(n, News::Plain(Event::Unheard))));
}

#[test]
fn a_song_starts_its_album_from_there() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayList(FROM_THE_THIRD));
    let asked = t.asked();
    let at = |what: &str| asked.iter().position(|a| a.starts_with(what)).unwrap_or_else(|| panic!("{what} isn't in {asked:?}"));
    assert_eq!(asked[at("Kitchen Seek")], "Kitchen Seek 3");
    assert!(at("Kitchen SetAVTransportURI") < at("Kitchen Seek") && at("Kitchen Seek") < at("Kitchen Play"));
}

#[test]
fn a_timer_nobody_plays_is_told() {
    let (home, notes) = (Household::usual(), in_kitchen());
    home.speakers.borrow_mut().iter_mut().for_each(|s| s.takes_clips = false);
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Ring);
    assert!(t.wait(0).iter().any(|n| matches!(n, News::Plain(Event::Unheard))));
    home.speakers.borrow_mut()[2].takes_clips = true;
    t.perform(Order::Ring);
    assert!(!t.wait(0).iter().any(|n| matches!(n, News::Plain(Event::Unheard))));
}

#[test]
fn asks_nothing_without_a_network_and_looks_again_after() {
    let (home, notes) = (Household::usual(), in_kitchen());
    *home.offline.borrow_mut() = true;
    let mut t = Try::new(&home, &notes);
    t.perform(Order::PlayStation(0));
    // The knob already shows it as if it were about to play.
    assert_eq!(state(&t.wait(5_000)), Some(State::Stopped));
    t.perform(Order::Ring);
    assert!(t.wait(0).iter().any(|n| matches!(n, News::Plain(Event::Unheard))));
    assert!(t.asked().is_empty());
    *home.offline.borrow_mut() = false;
    assert_eq!(rooms(&t.wait(1_000)).unwrap().1, 0b011);
    // Someone regrouped while it was away.
    *home.offline.borrow_mut() = true;
    t.wait(2_000);
    home.speakers.borrow_mut()[2].lead = "B1";
    *home.offline.borrow_mut() = false;
    assert_eq!(rooms(&t.wait(1_000)).unwrap().1, 0b010);
}

#[test]
fn a_speaker_that_goes_away_stops_being_shown_as_playing() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    // Just before it looks who's there again.
    assert_eq!(state(&t.wait(14_500)), Some(State::Playing));
    home.speakers.borrow_mut().iter_mut().take(3).for_each(|s| s.off = true);
    let news = t.wait(20_000);
    assert_eq!(state(&news), Some(State::Stopped));
    // Its room is remembered for when it's back.
    assert_eq!(rooms(&news).unwrap(), (vec!["Office".into()], 0));
    home.speakers.borrow_mut().iter_mut().for_each(|s| s.off = false);
    assert_eq!(rooms(&t.wait(20_000)).unwrap().1, 0b011);
}

fn now(uri: &str, about: &str) -> Now {
    let answer = format!(
        "<TrackMetaData>{}</TrackMetaData><TrackURI>{}</TrackURI>",
        escape(about),
        escape(uri)
    );
    Now::parse(&answer, "10.0.0.1:1400".parse().unwrap(), STATIONS)
}

#[test]
fn names_where_sound_comes_from() {
    for (uri, from) in [
        ("x-sonos-vli:K1:1,airplay:abc", "AirPlay"),
        (SPOTIFY, "Spotify"),
        ("x-sonos-spotify:spotify%3atrack%3a1?sid=9&flags=0&sn=7", "Spotify"),
        ("x-sonos-http:song%3a1.mp4?sid=204&flags=8", "Apple Music"),
        ("x-sonos-htastream:RINCON_1:spdif", "TV"),
        ("x-rincon-stream:RINCON_1", "Line-in"),
        ("x-rincon-mp3radio://somewhere/else", "Radio"),
        ("", ""),
    ] {
        assert_eq!(now(uri, "NOT_IMPLEMENTED").title, from, "{uri}");
    }
    assert!(now("x-sonos-htastream:R:spdif", "").known);
    assert_eq!(now("x-sonos-spotify:spotify%3aepisode%3a1?sid=9&flags=0&sn=7", "").source, Source::Podcast);
    assert!(!now(SPOTIFY, "NOT_IMPLEMENTED").known);
}

#[test]
fn reads_what_a_stream_says_is_on() {
    let about = |s: &str| format!("<dc:title>p3.m3u8</dc:title><r:streamContent>{}</r:streamContent>", escape(s));
    let on = now("x-rincon-mp3radio://a/b", &about("TYPE=SNG|TITLE Blå|ARTIST Hav & Sand|ALBUM "));
    assert_eq!((on.title.as_str(), on.by.as_str()), ("Blå", "Hav & Sand"));
    let on = now("x-rincon-mp3radio://a/b", &about("Hav - Blå - live"));
    assert_eq!((on.title.as_str(), on.by.as_str()), ("Blå - live", "Hav"));
}

#[test]
fn knows_a_station_however_sonos_spells_it() {
    let i = 4;
    let bare = STATIONS[i].url.split("://").nth(1).unwrap();
    for uri in [format!("x-rincon-mp3radio://http://{bare}"), format!("x-rincon-mp3radio://{bare}"), STATIONS[i].url.into()] {
        assert_eq!(now(&uri, "").source, Source::Station(i));
    }
    assert_eq!(now("x-rincon-mp3radio://somewhere/else", "").source, Source::Other);
}

#[test]
fn a_home_theater_s_parts_aren_t_rooms() {
    let state = "<ZoneGroupState><ZoneGroups><ZoneGroup Coordinator=\"A\"><ZoneGroupMember UUID=\"A\" \
        Location=\"http://1.2.3.4:1400/x\" ZoneName=\"Tom &amp; Kari&apos;s\"><Satellite UUID=\"S\" \
        Location=\"http://1.2.3.5:1400/x\" Invisible=\"1\"/></ZoneGroupMember></ZoneGroup></ZoneGroups></ZoneGroupState>";
    let all = sonos::household(&format!("<ZoneGroupState>{}</ZoneGroupState>", escape(state)));
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].room.as_str(), all[0].hidden), ("Tom & Kari's", false));
}

#[test]
fn a_playlist_takes_the_place_of_what_was_queued() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(100);
    home.asked.borrow_mut().clear();
    t.perform(Order::PlayList(PLAYLIST));
    let add = "Kitchen AddURIToQueue x-rincon-cpcontainer:1006206cspotify%3aplaylist%3aabc";
    let asked = home.asked.borrow();
    let (adds, rest) = asked.split_at(asked.len() - 3);
    assert!(adds.iter().all(|a| a == add), "until the speaker takes it");
    assert_eq!(rest, ["Kitchen RemoveTrackRangeFromQueue 4", "Kitchen SetAVTransportURI x-rincon-queue:K1#0", "Kitchen Play"]);
}

/// As the Sonos app has them among its favorites.
#[test]
fn what_is_no_playlist_goes_by_other_names() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(100);
    let wanted = [
        (LIKED_SONGS, "x-rincon-cpcontainer:100e206cyour_songs"),
        (ALBUM, "x-rincon-cpcontainer:1004206cspotify%3aalbum%3ax"),
        (EPISODE, "spotify%3aepisode%3ax"),
    ];
    for (list, wanted) in wanted {
        home.asked.borrow_mut().clear();
        t.perform(Order::PlayList(list));
        assert_eq!(home.asked.borrow()[0], format!("Kitchen AddURIToQueue {wanted}"));
    }
}

#[test]
fn a_podcast_goes_on_and_back_but_not_past_its_ends() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(100);
    t.asked();
    for (by, to) in [(30, "0:01:10"), (-15, "0:00:25"), (-60, "0:00:00"), (600, "0:03:44")] {
        home.speakers.borrow_mut()[0].at.0 = 40;
        t.perform(Order::Jump(by));
        assert_eq!(t.asked(), [format!("Kitchen Seek {to}")]);
    }
}

#[test]
fn an_episode_goes_on_where_someone_left_it() {
    for stiff in [false, true] {
        let (home, notes) = (Household::usual(), in_kitchen());
        home.speakers.borrow_mut()[0].stiff = stiff;
        let mut t = Try::new(&home, &notes);
        let left = |news: &[News]| news.iter().rev().find_map(|n| if let News::Unfinished(all) = n { Some(all.clone()) } else { None });
        assert_eq!(left(&t.wait(100)), Some(vec![]));
        let is_at = |uri: &str, player, at| {
            let k = &mut home.speakers.borrow_mut()[0];
            (k.uri, k.player, k.at, k.about) = (uri.into(), player, (at, 3600), song("Gulls", "Birds"));
        };
        let gulls = "x-sonos-spotify:spotify%3aepisode%3ax?sid=9&flags=8232&sn=1";
        is_at(gulls, "PLAYING", 30);
        assert_eq!(left(&t.wait(5_000)), None);
        is_at(gulls, "PLAYING", 1200);
        assert_eq!(left(&t.wait(5_000)), None, "it's still on");
        is_at(gulls, "PAUSED_PLAYBACK", 1210);
        let all = left(&t.wait(5_000)).unwrap();
        assert_eq!(all.iter().map(|p| (p.title.as_str(), p.show.as_str(), p.left())).collect::<Vec<_>>(), [("Gulls", "Birds", 40)]);
        assert_eq!(left(&t.wait(60_000)), None, "nothing new");
        let id = all[0].id();
        is_at("", "STOPPED", 0);

        // The plug was out, and Spotify hasn't answered yet.
        let mut t = Try::new(&home, &notes);
        assert_eq!(left(&t.wait(3_000)), Some(all));
        t.asked();
        t.perform(Order::PlayList(id));
        is_at(gulls, "PLAYING", if stiff { 0 } else { 1205 });
        t.wait(5_000);
        let asked = t.asked();
        let seeks = asked.iter().filter(|a| *a == "Kitchen Seek 0:20:05").count();
        assert_eq!(seeks, 1 + stiff as usize, "{asked:?}");
        assert_eq!(home.speakers.borrow()[0].at.0, 1205);

        is_at(gulls, "PLAYING", 3550);
        assert_eq!(left(&t.wait(200_000)), Some(vec![]), "they've heard it");
        assert_eq!(notes.get(Key::Unfinished).unwrap(), "");
    }
}

#[test]
fn the_songs_lined_up_can_be_looked_through_and_played() {
    let (home, notes) = (Household::usual(), in_kitchen());
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.player, k.uri, k.about, k.queue) = ("PLAYING", "x-sonos-spotify:1?sid=9".into(), song("One", "Two"), (40, 3));
    }
    let mut t = Try::new(&home, &notes);
    let queue = |news: &[News]| news.iter().rev().find_map(|n| if let News::Plain(Event::Queue { at, of }) = n { Some((*at, *of)) } else { None });
    assert_eq!(queue(&t.wait(100)), Some((2, 40)));
    t.perform(Order::Songs(30));
    let news = t.wait(0);
    let Some(News::Songs { first: 18, of: 40, songs }) = news.iter().find(|n| matches!(n, News::Songs { .. })) else { panic!() };
    assert_eq!((songs.len(), songs[12].title.as_str(), songs[12].about.as_str()), (22, "Song & 30", "Band 30"));
    t.asked();
    t.perform(Order::PlaySong(30));
    assert_eq!(t.asked(), ["Kitchen Seek 31", "Kitchen Play"]);
    assert_eq!(queue(&t.wait(1_000)), Some((30, 40)));
    // A phone takes over, and only that knows what comes next.
    {
        let k = &mut home.speakers.borrow_mut()[0];
        (k.uri, k.queue) = (SPOTIFY.into(), (40, 0));
    }
    assert_eq!(queue(&t.wait(2_000)), Some((0, 0)));
}

#[test]
fn a_household_without_spotify_keeps_its_queue_and_says_so() {
    let (home, notes) = (Household::usual(), Notes::default());
    home.speakers.borrow_mut().iter_mut().for_each(|s| s.spotify = "none");
    let mut t = Try::new(&home, &notes);
    t.wait(100);
    t.sonos.news();
    home.asked.borrow_mut().clear();
    t.perform(Order::PlayList(PLAYLIST));
    assert!(home.asked.borrow().iter().all(|a| a.contains("AddURIToQueue")));
    assert!(t.sonos.news().iter().any(|n| matches!(n, News::Plain(Event::Refused))));
}

fn plays(home: &Household, i: usize, uri: &str) {
    let s = &mut home.speakers.borrow_mut()[i];
    (s.player, s.uri, s.about) = ("PLAYING", uri.into(), song("Vossabrygg", "Terje"));
}

const KITCHEN: u8 = 0b011;
const OFFICE: u8 = 0b100;

#[test]
fn it_picks_up_what_plays_elsewhere_while_its_own_room_is_quiet() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(1_000);
    plays(&home, 3, SPOTIFY);
    let news = t.wait(6_000);
    assert_eq!(rooms(&news).unwrap().1, OFFICE);
    assert_eq!(track(&news).unwrap().1, "Vossabrygg");
    t.asked();
    t.perform(Order::Skip(1));
    assert_eq!(t.asked(), ["Office Next"]);
    // The kitchen is still the one it's for.
    assert_eq!(notes.get(Key::Room).unwrap(), "K1");
    t.wait(61_000);
    plays(&home, 0, SPOTIFY);
    assert_eq!(rooms(&t.wait(6_000)).unwrap().1, KITCHEN);
}

#[test]
fn it_comes_home_when_that_is_over() {
    let (home, notes) = (Household::usual(), in_kitchen());
    plays(&home, 3, SPOTIFY);
    let mut t = Try::new(&home, &notes);
    assert_eq!(rooms(&t.wait(1_000)).unwrap().1, OFFICE, "at once when it starts");
    home.speakers.borrow_mut()[3].player = "PAUSED_PLAYBACK";
    assert!(rooms(&t.wait(30_000)).is_none(), "a pause is no end yet");
    assert_eq!(rooms(&t.wait(40_000)).unwrap().1, KITCHEN);
}

#[test]
fn what_is_started_here_plays_at_home_and_the_other_room_keeps_its_music() {
    let (home, notes) = (Household::usual(), in_kitchen());
    plays(&home, 3, SPOTIFY);
    let mut t = Try::new(&home, &notes);
    t.wait(1_000);
    t.asked();
    t.perform(Order::PlayStation(2));
    assert!(t.asked().iter().all(|a| a.starts_with("Kitchen ")));
    let news = t.wait(5_000);
    assert_eq!((rooms(&news).unwrap().1, track(&news).unwrap().0), (KITCHEN, Source::Station(2)));
    assert_eq!(home.speakers.borrow()[3].player, "PLAYING");
}

#[test]
fn a_timer_rings_at_home_wherever_the_music_is() {
    let (home, notes) = (Household::usual(), in_kitchen());
    plays(&home, 3, SPOTIFY);
    let mut t = Try::new(&home, &notes);
    t.wait(1_000);
    t.asked();
    t.perform(Order::Ring);
    assert_eq!(t.asked(), ["Bathroom clip", "Kitchen clip"]);
}

fn homes(news: &[News]) -> Vec<Option<u8>> {
    news.iter().filter_map(|n| if let News::Plain(Event::Home(home)) = n { Some(*home) } else { None }).collect()
}

#[test]
fn a_room_chosen_by_hand_stays_and_a_tv_is_nothing_to_go_to() {
    let (home, notes) = (Household::usual(), in_kitchen());
    plays(&home, 3, "x-sonos-htastream:O1:spdif");
    let mut t = Try::new(&home, &notes);
    assert_eq!(rooms(&t.wait(20_000)).unwrap().1, KITCHEN);
    plays(&home, 3, SPOTIFY);
    t.perform(Order::Room(1));
    let news = t.wait(60_000);
    assert!(rooms(&news).is_none() && homes(&news).is_empty());
    t.perform(Order::Room(0));
    assert_eq!(homes(&t.wait(0)), [Some(0)]);
}

#[test]
fn rooms_joined_from_afar_do_not_become_its_own() {
    let (home, notes) = (Household::usual(), in_kitchen());
    plays(&home, 3, SPOTIFY);
    let mut t = Try::new(&home, &notes);
    t.wait(1_000);
    // The kitchen joins the office: that's home, with music.
    t.perform(Order::Group(0b110));
    let news = t.wait(5_000);
    assert_eq!(rooms(&news).unwrap().1, 0b110);
    assert_eq!((notes.get(Key::Room).unwrap(), track(&news).unwrap().1), ("K1".into(), "Vossabrygg".into()));
}

#[test]
fn a_speaker_that_is_gone_for_a_moment_is_still_the_knob_s_own() {
    let (home, notes) = (Household::usual(), in_kitchen());
    home.speakers.borrow_mut().iter_mut().take(3).for_each(|s| s.off = true);
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    assert_eq!(state(&t.wait(0)), Some(State::Stopped));
    assert!(t.asked().is_empty(), "nobody asked for music in the office");
    assert_eq!(notes.get(Key::Room), Some("K1".into()));
}

#[test]
fn a_playlist_that_is_turned_down_leaves_the_songs_that_were_there() {
    let (home, notes) = (Household::usual(), in_kitchen());
    plays(&home, 0, SPOTIFY);
    home.speakers.borrow_mut()[0].queue = (40, 3);
    home.speakers.borrow_mut()[0].spotify = "none";
    let mut t = Try::new(&home, &notes);
    t.wait(1_000);
    t.perform(Order::PlayList(PLAYLIST));
    let news = t.wait(2_000);
    assert!(news.iter().any(|n| matches!(n, News::Plain(Event::Queue { at: 2, of: 40 }))));
}

#[test]
fn rooms_chosen_without_a_network_go_back_to_what_they_were() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(1_000);
    *home.offline.borrow_mut() = true;
    t.perform(Order::Group(0b111));
    t.wait(3_000);
    *home.offline.borrow_mut() = false;
    assert_eq!(rooms(&t.wait(2_000)).unwrap().1, KITCHEN);
}

#[test]
fn a_network_lost_while_a_station_fades_out_only_delays_that() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    t.wait(2_000);
    t.perform(Order::Pause);
    t.wait(500);
    *home.offline.borrow_mut() = true;
    t.wait(5_000);
    *home.offline.borrow_mut() = false;
    t.wait(2_000);
    let speakers = home.speakers.borrow();
    assert_eq!((speakers[0].player, speakers[0].volume), ("STOPPED", 20));
}

#[test]
fn rooms_tapped_one_after_the_other_end_up_as_they_were_left() {
    let (home, notes) = (Household::usual(), in_kitchen());
    home.speakers.borrow_mut()[0].player = "PLAYING";
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Group(0b111));
    t.wait(300);
    t.asked();
    // What came of the first isn't known yet.
    t.perform(Order::Group(0b110));
    t.perform(Order::Group(KITCHEN));
    assert!(t.asked().is_empty());
    let news = t.wait(4_000);
    assert_eq!(t.asked(), ["Office BecomeCoordinatorOfStandaloneGroup"]);
    let told: Vec<u8> = news.iter().filter_map(|n| if let News::Rooms(_, bits) = n { Some(*bits) } else { None }).collect();
    assert_eq!(told, [KITCHEN], "nothing in between");
}

#[test]
fn a_speaker_gets_its_time_to_settle_after_a_slow_answer() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    // That took a while.
    t.now += 2_000;
    block_on(t.sonos.tick(t.now));
    assert!(state(&t.wait(300)).is_none());
    assert_eq!(state(&t.wait(400)), Some(State::Playing));
}

#[test]
fn rooms_asked_for_are_the_same_ones_after_another_drops_out() {
    let (home, notes) = (Household::usual(), in_kitchen());
    home.speakers.borrow_mut()[0].player = "PLAYING";
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::Group(0b111));
    t.wait(300);
    t.asked();
    // Without the office. Then the bathroom is unplugged.
    t.perform(Order::Group(KITCHEN));
    home.speakers.borrow_mut()[2].off = true;
    t.wait(4_000);
    assert_eq!(t.asked(), ["Office BecomeCoordinatorOfStandaloneGroup"]);
}

#[test]
fn rooms_change_only_after_a_station_has_faded_out() {
    let (home, notes) = (Household::usual(), in_kitchen());
    let mut t = Try::new(&home, &notes);
    t.wait(0);
    t.perform(Order::PlayStation(0));
    t.wait(2_000);
    t.perform(Order::Group(0b111));
    t.wait(300);
    t.perform(Order::Group(0b100));
    t.perform(Order::Pause);
    t.wait(1_300);
    let asked = t.asked();
    let at = |what: &str| asked.iter().position(|a| a.starts_with(what)).unwrap_or_else(|| panic!("no {what}: {asked:?}"));
    assert!(at("Kitchen Stop") < at("Kitchen BecomeCoordinator"));
    assert_eq!(home.speakers.borrow()[0].volume, 20);
}

#[test]
fn news_from_before_an_order_isn_t_told() {
    let playing = News::Plain(Event::State(State::Playing));
    let rooms = News::Rooms(vec!["Kitchen".into()], 1);
    let mut shell = Box::new(Shell::new(Modules::ALL));
    let mut front = Front::new();
    assert!(!outdated(&playing) && !outdated(&rooms));
    shell.services.act(Order::Pause);
    front.tick(&mut shell, 0);
    assert!(outdated(&playing) && !outdated(&rooms));
    shell.services.act(Order::Group(1));
    front.tick(&mut shell, 0);
    assert!(outdated(&rooms) && !outdated(&Event::Queue { at: 0, of: 0 }.into()));
}
