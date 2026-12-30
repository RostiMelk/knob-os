use alloc::string::String;
use alloc::vec::Vec;
use core::net::{Ipv4Addr, SocketAddrV4};

use crate::xml::{attribute, unescape};
use crate::{net, xml};

/// A speaker. Several can be one room: a stereo pair, or a TV and its
/// surrounds.
#[derive(Clone, PartialEq, Debug)]
pub struct Member {
    pub id: String,
    pub room: String,
    pub at: SocketAddrV4,
    /// Who runs the group it's in, itself if it's alone.
    pub lead: String,
    /// The other half of a pair and the like, which isn't a room.
    pub hidden: bool,
}

/// Everyone in the answer to `GetZoneGroupState`.
pub fn parse(answer: &str) -> Vec<Member> {
    let mut out = Vec::new();
    let state = unescape(xml::text(answer, "ZoneGroupState").unwrap_or(answer));
    // Those listed as vanished can't be reached.
    let state = state.split("<VanishedDevices").next().unwrap_or("");
    for group in state.split("<ZoneGroup ").skip(1) {
        let lead = attribute(group, "Coordinator").unwrap_or_default();
        for member in group.split("<ZoneGroupMember ").skip(1) {
            // Only its own tag: what's nested in it is hidden, it isn't.
            let get = |name| attribute(member, name).unwrap_or_default();
            let Some(at) = address(get("Location")) else { continue };
            if get("UUID").is_empty() {
                continue;
            }
            out.push(Member {
                id: get("UUID").into(),
                // The name was escaped once more before all of it was.
                room: unescape(get("ZoneName")),
                at,
                lead: lead.into(),
                hidden: get("Invisible") == "1",
            });
        }
    }
    out
}

pub fn address(url: &str) -> Option<SocketAddrV4> {
    let (_, host, port, _) = net::split(url)?;
    let ip: Ipv4Addr = host.parse().ok()?;
    Some(SocketAddrV4::new(ip, if port == 0 { super::PORT } else { port }))
}
