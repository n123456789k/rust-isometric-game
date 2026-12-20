use web_time::Instant;

use proto::messages::{JukeboxSongDisks, NowPlaying, SongDisk, SongInfo, parse_song_ids, write_song_infos, write_user_song_disks};
use proto::wire::Reader;

use super::room::Sink;

pub const FURNI: &[(&str, i32, i32, f64, i32, &str)] =
    &[("soundblock", 10, 8, 0.0, 2, "0"), ("soundblock_breakbeat", 5, 11, 2.0, 2, "0")];

const FULL_VOLUME: i32 = 100;
const CHAT_STYLE: i32 = 1;
const MS_PER_BAR: i32 = 1995;
const JUKEBOX_SLOTS: i32 = 20;

struct DemoSong {
    id: i32,
    disk: i32,
    name: &'static str,
    creator: &'static str,
    bars: i32,
    data: &'static str,
}

const SONGS: [DemoSong; 2] = [
    DemoSong { id: 9001, disk: 501, name: "Lobby Groove", creator: "Demo", bars: 8, data: "1:4,8:2:1,8:3:2,4;0,2;3,2:4:0,4;9,4" },
    DemoSong { id: 9002, disk: 502, name: "Night Shift", creator: "Demo", bars: 8, data: "1:6,4;8,4:2:7,8" },
];

impl DemoSong {
    fn length(&self) -> i32 {
        self.bars * MS_PER_BAR
    }

    fn info(&self) -> SongInfo {
        SongInfo {
            id: self.id,
            code: String::new(),
            name: self.name.into(),
            data: self.data.into(),
            length: self.length(),
            creator: self.creator.into(),
        }
    }

    fn disk(&self) -> SongDisk {
        SongDisk { disk_id: self.disk, song_id: self.id }
    }
}

pub struct DemoMusic {
    started: Instant,
}

impl Default for DemoMusic {
    fn default() -> Self {
        Self { started: Instant::now() }
    }
}

impl DemoMusic {
    pub fn handles(name: &str) -> bool {
        matches!(name, "GetSoundSettings" | "GetNowPlaying" | "GetSongInfo" | "GetJukeboxPlayList" | "GetUserSongDisks")
    }

    pub fn reply(&self, out: &mut impl Sink, name: &str, r: &mut Reader) -> Result<(), String> {
        match name {
            "GetSoundSettings" => out.send("AccountPreferences", |w| {
                w.int(FULL_VOLUME).int(FULL_VOLUME).int(FULL_VOLUME);
                w.bool(false).bool(false).bool(false).int(0).int(CHAT_STYLE);
                w.bool(false).bool(false).bool(false).int(0).bool(false);
            }),
            "GetNowPlaying" => out.send("NowPlaying", |w| self.now_playing().write(w)),
            "GetSongInfo" => {
                let ids = parse_song_ids(r).unwrap_or_default();
                let songs: Vec<SongInfo> = SONGS.iter().filter(|s| ids.contains(&s.id)).map(DemoSong::info).collect();
                out.send("TraxSongInfo", |w| write_song_infos(w, &songs))
            }
            "GetJukeboxPlayList" => out.send("JukeboxSongDisks", |w| {
                JukeboxSongDisks { max_length: JUKEBOX_SLOTS, disks: SONGS.iter().map(DemoSong::disk).collect() }.write(w)
            }),
            "GetUserSongDisks" => out.send("UserSongDisksInventory", |w| write_user_song_disks(w, &[])),
            _ => Ok(()),
        }
    }

    fn now_playing(&self) -> NowPlaying {
        let total: i32 = SONGS.iter().map(DemoSong::length).sum();
        let mut at = (self.started.elapsed().as_millis() % total as u128) as i32;
        let mut current = 0;
        while at >= SONGS[current].length() {
            at -= SONGS[current].length();
            current += 1;
        }
        let next = (current + 1) % SONGS.len();
        NowPlaying {
            current_song_id: SONGS[current].id,
            current_position: current as i32,
            next_song_id: SONGS[next].id,
            next_position: next as i32,
            sync_count: at,
        }
    }
}

#[cfg(test)]
mod tests {
    use proto::messages::write_song_ids;

    use super::*;

    fn ids_request(ids: &[i32]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut w = proto::wire::Writer::begin(&mut bytes, 0);
        write_song_ids(&mut w, ids);
        w.finish();
        bytes[6..].to_vec()
    }

    #[test]
    fn now_playing_starts_with_the_first_song() {
        let music = DemoMusic::default();
        let now = music.now_playing();
        assert_eq!(now.current_song_id, SONGS[0].id);
        assert_eq!(now.next_song_id, SONGS[1].id);
        assert!(now.sync_count < SONGS[0].length());
    }

    #[test]
    fn song_info_answers_only_known_ids() {
        let bytes = ids_request(&[9002, 7]);
        let ids = parse_song_ids(&mut Reader::new(&bytes)).unwrap();
        assert_eq!(ids, vec![9002, 7]);
        let songs: Vec<i32> = SONGS.iter().filter(|s| ids.contains(&s.id)).map(|s| s.id).collect();
        assert_eq!(songs, vec![9002]);
    }
}
