//! PoE 2 Speedrun Campaign HUD verisi, poligon harita silüetleri ve `Client.txt` bölge takipçisi.
//!
//! Yalnızca oyunun ilerlemesi için **şart** görevler ve **kalıcı güç/pasif puan**
//! veren görevler (Passive Skill Point, Spirit, Resistance, Max Life) tutulur;
//! zaman kaybettiren yan görevler elenerek speedrun için optimize edilmiştir.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestKind {
    Mandatory,
    PassiveOrPerm,
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct CampaignObjective {
    pub kind: QuestKind,
    pub marker: &'static str, // "a", "b", "→"
    pub text: &'static str,
    pub reward: Option<&'static str>,
    /// Oyunun sağındaki görev metniyle eşleştirmek için anahtar kelimeler.
    pub quest_keywords: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Door,
    Waypoint,
    Boss,
    PassivePoi,
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutNode {
    pub marker: &'static str,
    pub label: &'static str,
    pub kind: NodeKind,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct ZoneLayout {
    /// Haritanın dış silüet poligonu (0.0..1.0 normalize).
    pub outline: &'static [(f32, f32)],
    /// Harita içi engel/boşluk kesitleri.
    pub obstacles: &'static [&'static [(f32, f32)]],
    /// Speedrun için en hızlı rota çizgisi.
    pub speedrun_path: &'static [(f32, f32)],
    pub nodes: &'static [LayoutNode],
}

#[derive(Debug, Clone, Copy)]
pub struct ZoneInfo {
    pub act: u8,
    pub name: &'static str,
    pub level: u8,
    /// Üstte gösterilen tek satırlık speedrun rota zinciri.
    pub speedrun_route: &'static [&'static str],
    pub objectives: &'static [CampaignObjective],
    pub layouts: &'static [ZoneLayout],
}

const fn obj(
    kind: QuestKind,
    marker: &'static str,
    text: &'static str,
    reward: Option<&'static str>,
    quest_keywords: &'static [&'static str],
) -> CampaignObjective {
    CampaignObjective {
        kind,
        marker,
        text,
        reward,
        quest_keywords,
    }
}

const fn node(
    marker: &'static str,
    label: &'static str,
    kind: NodeKind,
    x: f32,
    y: f32,
) -> LayoutNode {
    LayoutNode {
        marker,
        label,
        kind,
        x,
        y,
    }
}

// Ortak küçük engel poligonları
const OBS_ISLAND_1: &[(f32, f32)] = &[(0.24, 0.42), (0.31, 0.36), (0.37, 0.41), (0.34, 0.49), (0.26, 0.48)];
const OBS_ISLAND_2: &[(f32, f32)] = &[(0.48, 0.28), (0.56, 0.25), (0.59, 0.33), (0.52, 0.37), (0.46, 0.34)];
const OBS_ISLAND_3: &[(f32, f32)] = &[(0.58, 0.56), (0.68, 0.52), (0.72, 0.60), (0.65, 0.66), (0.56, 0.63)];
const OBS_ISLAND_4: &[(f32, f32)] = &[(0.34, 0.62), (0.42, 0.58), (0.45, 0.67), (0.37, 0.70)];
const OBS_MID_L: &[(f32, f32)] = &[(0.28, 0.38), (0.36, 0.34), (0.39, 0.44), (0.30, 0.47)];
const OBS_MID_R: &[(f32, f32)] = &[(0.60, 0.48), (0.69, 0.44), (0.72, 0.54), (0.62, 0.58)];

pub static CAMPAIGN_ZONES: &[ZoneInfo] = &[
    // --- ACT 1 ---
    ZoneInfo {
        act: 1,
        name: "The Riverbank",
        level: 1,
        speedrun_route: &["Sahil", "Bloated Miller", "Clearfell Encampment"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "a",
                "Kill The Bloated Miller",
                Some("Kasaba girişi"),
                &["miller", "riverbank", "safety"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter Clearfell Encampment",
                None,
                &["encampment", "enter"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.10, 0.85), (0.28, 0.72), (0.42, 0.58), (0.64, 0.42),
                (0.86, 0.16), (0.94, 0.24), (0.76, 0.50), (0.52, 0.70),
                (0.24, 0.90),
            ],
            obstacles: &[],
            speedrun_path: &[(0.16, 0.82), (0.50, 0.56), (0.80, 0.28), (0.88, 0.20)],
            nodes: &[
                node("S", "Başlangıç", NodeKind::Waypoint, 0.16, 0.82),
                node("a", "Bloated Miller", NodeKind::Boss, 0.80, 0.28),
                node("→", "Encampment", NodeKind::Door, 0.88, 0.20),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "Clearfell Encampment",
        level: 1,
        speedrun_route: &["Renly ile konuş", "Clearfell'e çık"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "a",
                "Speak to Renly -> Exit to Clearfell",
                None,
                &["renly", "clearfell", "reaching"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.22, 0.72), (0.20, 0.52), (0.24, 0.34), (0.42, 0.22), (0.60, 0.18),
                (0.84, 0.24), (0.86, 0.44), (0.80, 0.68), (0.62, 0.78), (0.42, 0.82),
            ],
            obstacles: &[OBS_ISLAND_1, OBS_ISLAND_3],
            speedrun_path: &[(0.48, 0.58), (0.76, 0.24)],
            nodes: &[
                node("W", "Waypoint", NodeKind::Waypoint, 0.48, 0.58),
                node("→", "Clearfell", NodeKind::Door, 0.76, 0.24),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "Clearfell",
        level: 2,
        speedrun_route: &["Clearfell", "Beira (+10% Cold Res)", "The Grelwood"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Kill Beira of the Rotten Pack",
                Some("+10% Cold Resistance"),
                &["beira", "rotten", "pack", "reaching"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Travel to The Grelwood (Mud Burrow'u atla)",
                None,
                &["grelwood", "entrance", "clearfell"],
            ),
        ],
        layouts: &[
            ZoneLayout {
                outline: &[
                    (0.18, 0.84), (0.12, 0.68), (0.10, 0.52), (0.16, 0.38), (0.24, 0.24),
                    (0.38, 0.16), (0.56, 0.12), (0.74, 0.14), (0.88, 0.18), (0.90, 0.34),
                    (0.84, 0.50), (0.74, 0.64), (0.64, 0.76), (0.52, 0.86), (0.36, 0.88),
                    (0.24, 0.82),
                ],
                obstacles: &[OBS_ISLAND_1, OBS_ISLAND_2, OBS_ISLAND_3, OBS_ISLAND_4],
                speedrun_path: &[(0.46, 0.82), (0.36, 0.52), (0.32, 0.30), (0.22, 0.34)],
                nodes: &[
                    node("S", "Encampment", NodeKind::Door, 0.46, 0.82),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.50, 0.72),
                    node("a", "Beira", NodeKind::Boss, 0.32, 0.30),
                    node("→", "The Grelwood", NodeKind::Door, 0.22, 0.34),
                    node("x", "Mud Burrow (Atla)", NodeKind::Door, 0.72, 0.20),
                ],
            },
            ZoneLayout {
                outline: &[
                    (0.18, 0.84), (0.12, 0.64), (0.14, 0.44), (0.22, 0.26), (0.36, 0.16),
                    (0.54, 0.14), (0.76, 0.16), (0.88, 0.28), (0.90, 0.44), (0.86, 0.64),
                    (0.82, 0.78), (0.64, 0.86), (0.44, 0.88), (0.28, 0.86),
                ],
                obstacles: &[OBS_ISLAND_1, OBS_ISLAND_2, OBS_ISLAND_3, OBS_ISLAND_4],
                speedrun_path: &[(0.24, 0.80), (0.48, 0.62), (0.70, 0.40), (0.82, 0.22)],
                nodes: &[
                    node("S", "Encampment", NodeKind::Door, 0.24, 0.80),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.30, 0.72),
                    node("a", "Beira", NodeKind::Boss, 0.70, 0.40),
                    node("→", "The Grelwood", NodeKind::Door, 0.82, 0.22),
                    node("x", "Mud Burrow (Atla)", NodeKind::Door, 0.24, 0.22),
                ],
            },
            ZoneLayout {
                outline: &[
                    (0.14, 0.26), (0.28, 0.16), (0.48, 0.14), (0.68, 0.16), (0.86, 0.22),
                    (0.90, 0.42), (0.88, 0.66), (0.78, 0.82), (0.62, 0.88), (0.44, 0.86),
                    (0.30, 0.82), (0.18, 0.70), (0.14, 0.58), (0.12, 0.40),
                ],
                obstacles: &[OBS_ISLAND_1, OBS_ISLAND_2, OBS_ISLAND_3],
                speedrun_path: &[(0.74, 0.82), (0.50, 0.52), (0.28, 0.32), (0.18, 0.22)],
                nodes: &[
                    node("S", "Encampment", NodeKind::Door, 0.74, 0.82),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.68, 0.72),
                    node("a", "Beira", NodeKind::Boss, 0.28, 0.32),
                    node("→", "The Grelwood", NodeKind::Door, 0.18, 0.22),
                    node("x", "Mud Burrow (Atla)", NodeKind::Door, 0.80, 0.24),
                ],
            },
        ],
    },
    ZoneInfo {
        act: 1,
        name: "The Grelwood",
        level: 4,
        speedrun_route: &["Tree of Souls (WP)", "The Red Vale", "The Grim Tangle"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "a",
                "Find Tree of Souls Waypoint",
                None,
                &["tree of souls", "mysterious shade", "secrets in the dark", "waypoint"],
            ),
            obj(
                QuestKind::Mandatory,
                "b",
                "Enter The Red Vale (Runic Seals)",
                None,
                &["red vale", "runic", "seals", "find the red vale"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter The Grim Tangle",
                None,
                &["grim tangle", "find the entrance"],
            ),
        ],
        layouts: &[
            ZoneLayout {
                outline: &[
                    (0.16, 0.82), (0.12, 0.60), (0.14, 0.34), (0.24, 0.20), (0.38, 0.16),
                    (0.58, 0.12), (0.78, 0.16), (0.88, 0.32), (0.88, 0.52), (0.86, 0.72),
                    (0.80, 0.84), (0.60, 0.88), (0.42, 0.88), (0.26, 0.86),
                ],
                obstacles: &[OBS_ISLAND_1, OBS_ISLAND_2, OBS_ISLAND_3, OBS_ISLAND_4],
                speedrun_path: &[(0.22, 0.78), (0.50, 0.50), (0.78, 0.68), (0.50, 0.50), (0.80, 0.22)],
                nodes: &[
                    node("S", "Clearfell", NodeKind::Door, 0.22, 0.78),
                    node("a", "Tree of Souls", NodeKind::Waypoint, 0.50, 0.50),
                    node("b", "The Red Vale", NodeKind::Door, 0.78, 0.68),
                    node("→", "The Grim Tangle", NodeKind::Door, 0.80, 0.22),
                ],
            },
            ZoneLayout {
                outline: &[
                    (0.16, 0.82), (0.12, 0.56), (0.14, 0.24), (0.32, 0.16), (0.52, 0.14),
                    (0.72, 0.16), (0.86, 0.24), (0.88, 0.50), (0.86, 0.78), (0.68, 0.86),
                    (0.50, 0.88), (0.30, 0.86),
                ],
                obstacles: &[OBS_ISLAND_1, OBS_ISLAND_2, OBS_ISLAND_3],
                speedrun_path: &[(0.76, 0.80), (0.50, 0.52), (0.22, 0.66), (0.50, 0.52), (0.22, 0.22)],
                nodes: &[
                    node("S", "Clearfell", NodeKind::Door, 0.76, 0.80),
                    node("a", "Tree of Souls", NodeKind::Waypoint, 0.50, 0.52),
                    node("b", "The Red Vale", NodeKind::Door, 0.22, 0.66),
                    node("→", "The Grim Tangle", NodeKind::Door, 0.22, 0.22),
                ],
            },
        ],
    },
    ZoneInfo {
        act: 1,
        name: "The Red Vale",
        level: 5,
        speedrun_route: &["3 Obelisk aktive et", "The Rust King", "WP -> Grelwood"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "a",
                "Activate 3 Obelisks & Kill The Rust King",
                Some("Runed Seals"),
                &["obelisk", "rust king", "vale", "secrets in the dark"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.14, 0.82), (0.16, 0.26), (0.50, 0.14), (0.86, 0.24),
                (0.86, 0.76), (0.48, 0.88),
            ],
            obstacles: &[OBS_MID_L, OBS_MID_R],
            speedrun_path: &[(0.20, 0.80), (0.28, 0.32), (0.76, 0.28), (0.68, 0.72), (0.50, 0.50)],
            nodes: &[
                node("S", "The Grelwood", NodeKind::Door, 0.20, 0.80),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.24, 0.70),
                node("1", "Obelisk 1", NodeKind::PassivePoi, 0.28, 0.32),
                node("2", "Obelisk 2", NodeKind::PassivePoi, 0.76, 0.28),
                node("3", "Obelisk 3", NodeKind::PassivePoi, 0.68, 0.72),
                node("a", "Rust King", NodeKind::Boss, 0.50, 0.50),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "The Grim Tangle",
        level: 6,
        speedrun_route: &["Doğrudan çıkışa koş", "Cemetery of the Eternals"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "→",
                "Run straight to Cemetery of the Eternals",
                None,
                &["cemetery", "grim tangle", "eternals"],
            ),
        ],
        layouts: &[
            ZoneLayout {
                outline: &[
                    (0.14, 0.82), (0.18, 0.48), (0.42, 0.28), (0.74, 0.16),
                    (0.88, 0.24), (0.76, 0.58), (0.48, 0.78), (0.24, 0.88),
                ],
                obstacles: &[OBS_ISLAND_2],
                speedrun_path: &[(0.20, 0.80), (0.50, 0.50), (0.80, 0.22)],
                nodes: &[
                    node("S", "The Grelwood", NodeKind::Door, 0.20, 0.80),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.28, 0.72),
                    node("→", "Cemetery", NodeKind::Door, 0.80, 0.22),
                ],
            },
            ZoneLayout {
                outline: &[
                    (0.86, 0.82), (0.82, 0.46), (0.56, 0.26), (0.26, 0.16),
                    (0.14, 0.26), (0.26, 0.60), (0.54, 0.78), (0.78, 0.88),
                ],
                obstacles: &[OBS_ISLAND_2],
                speedrun_path: &[(0.80, 0.80), (0.50, 0.50), (0.20, 0.22)],
                nodes: &[
                    node("S", "The Grelwood", NodeKind::Door, 0.80, 0.80),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.72, 0.72),
                    node("→", "Cemetery", NodeKind::Door, 0.20, 0.22),
                ],
            },
        ],
    },
    ZoneInfo {
        act: 1,
        name: "Cemetery of the Eternals",
        level: 7,
        speedrun_route: &["Mausoleum (Draven)", "Tomb (Asinia)", "Lachlann", "Hunting Grounds"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "a",
                "Mausoleum (Kill Draven) & Tomb (Kill Asinia)",
                None,
                &["mausoleum", "tomb", "draven", "asinia", "sorrow among stones"],
            ),
            obj(
                QuestKind::Mandatory,
                "b",
                "Kill Lachlann -> Enter Hunting Grounds",
                None,
                &["lachlann", "hunting grounds", "cemetery"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.16, 0.84), (0.14, 0.24), (0.50, 0.12), (0.86, 0.24),
                (0.86, 0.82), (0.50, 0.88),
            ],
            obstacles: &[OBS_MID_L, OBS_MID_R],
            speedrun_path: &[(0.20, 0.80), (0.22, 0.24), (0.80, 0.26), (0.50, 0.54), (0.50, 0.16)],
            nodes: &[
                node("S", "Grim Tangle", NodeKind::Door, 0.20, 0.80),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.44, 0.60),
                node("a", "Mausoleum", NodeKind::Door, 0.22, 0.24),
                node("a", "Tomb of Consort", NodeKind::Door, 0.80, 0.26),
                node("b", "Lachlann", NodeKind::Boss, 0.50, 0.54),
                node("→", "Hunting Grounds", NodeKind::Door, 0.50, 0.16),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "Hunting Grounds",
        level: 10,
        speedrun_route: &["The Crowbell (+2 Passive)", "Freythorn (+30 Spirit)", "Ogham Farmlands"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Kill The Crowbell",
                Some("+2 Passive Skill Points"),
                &["crowbell", "hunting"],
            ),
            obj(
                QuestKind::PassiveOrPerm,
                "b",
                "Enter Freythorn (King in the Mists)",
                Some("+30 Spirit"),
                &["freythorn", "ritual", "spirit"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter Ogham Farmlands",
                None,
                &["farmlands", "ogham"],
            ),
        ],
        layouts: &[
            ZoneLayout {
                outline: &[
                    (0.14, 0.82), (0.14, 0.24), (0.52, 0.14), (0.86, 0.20),
                    (0.88, 0.72), (0.54, 0.86),
                ],
                obstacles: &[OBS_MID_L, OBS_MID_R],
                speedrun_path: &[(0.20, 0.80), (0.30, 0.30), (0.78, 0.66), (0.80, 0.22)],
                nodes: &[
                    node("S", "Cemetery", NodeKind::Door, 0.20, 0.80),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.26, 0.72),
                    node("a", "The Crowbell", NodeKind::PassivePoi, 0.30, 0.30),
                    node("b", "Freythorn", NodeKind::Door, 0.78, 0.66),
                    node("→", "Ogham Farmlands", NodeKind::Door, 0.80, 0.22),
                ],
            },
            ZoneLayout {
                outline: &[
                    (0.86, 0.82), (0.86, 0.24), (0.48, 0.14), (0.14, 0.20),
                    (0.12, 0.72), (0.46, 0.86),
                ],
                obstacles: &[OBS_MID_L, OBS_MID_R],
                speedrun_path: &[(0.80, 0.80), (0.68, 0.34), (0.22, 0.66), (0.22, 0.22)],
                nodes: &[
                    node("S", "Cemetery", NodeKind::Door, 0.80, 0.80),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.74, 0.72),
                    node("a", "The Crowbell", NodeKind::PassivePoi, 0.68, 0.34),
                    node("b", "Freythorn", NodeKind::Door, 0.22, 0.66),
                    node("→", "Ogham Farmlands", NodeKind::Door, 0.22, 0.22),
                ],
            },
        ],
    },
    ZoneInfo {
        act: 1,
        name: "Freythorn",
        level: 11,
        speedrun_route: &["3 Ritual Altar", "King in the Mists (+30 Spirit)"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "3 Ritual -> Kill King in the Mists",
                Some("+30 Spirit"),
                &["ritual", "king in the mists", "freythorn", "ominous altars"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.16, 0.82), (0.16, 0.32), (0.50, 0.14), (0.84, 0.20),
                (0.84, 0.74), (0.48, 0.86),
            ],
            obstacles: &[OBS_ISLAND_2],
            speedrun_path: &[(0.22, 0.80), (0.30, 0.42), (0.68, 0.60), (0.76, 0.22)],
            nodes: &[
                node("S", "Hunting Grounds", NodeKind::Door, 0.22, 0.80),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.28, 0.70),
                node("a", "King in the Mists", NodeKind::PassivePoi, 0.76, 0.22),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "Ogham Farmlands",
        level: 12,
        speedrun_route: &["Una's Lute (+2 Passive)", "Ogham Village"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Find Una's Lute (Hut)",
                Some("+2 Passive Skill Points"),
                &["lute", "una", "farmlands"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter Ogham Village",
                None,
                &["village", "ogham"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.14, 0.82), (0.16, 0.24), (0.54, 0.14), (0.86, 0.20),
                (0.86, 0.78), (0.48, 0.88),
            ],
            obstacles: &[OBS_MID_L, OBS_MID_R],
            speedrun_path: &[(0.18, 0.80), (0.32, 0.36), (0.82, 0.22)],
            nodes: &[
                node("S", "Hunting Grounds", NodeKind::Door, 0.18, 0.80),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.26, 0.72),
                node("a", "Una's Lute", NodeKind::PassivePoi, 0.32, 0.36),
                node("→", "Ogham Village", NodeKind::Door, 0.82, 0.22),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "Ogham Village",
        level: 13,
        speedrun_route: &["The Executioner", "The Manor Ramparts"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "a",
                "Kill The Executioner -> Enter Manor Ramparts",
                None,
                &["executioner", "ramparts", "village", "trail of corruption"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.16, 0.84), (0.14, 0.34), (0.48, 0.14), (0.84, 0.16),
                (0.86, 0.74), (0.46, 0.88),
            ],
            obstacles: &[OBS_ISLAND_2],
            speedrun_path: &[(0.20, 0.82), (0.50, 0.34), (0.80, 0.18)],
            nodes: &[
                node("S", "Farmlands", NodeKind::Door, 0.20, 0.82),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.28, 0.72),
                node("a", "The Executioner", NodeKind::Boss, 0.50, 0.34),
                node("→", "Manor Ramparts", NodeKind::Door, 0.80, 0.18),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "The Manor Ramparts",
        level: 14,
        speedrun_route: &["Doğrudan Ogham Manor'a koş"],
        objectives: &[
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter Ogham Manor",
                None,
                &["manor", "ramparts"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.14, 0.82), (0.28, 0.48), (0.64, 0.22), (0.88, 0.16),
                (0.86, 0.42), (0.54, 0.68), (0.28, 0.88),
            ],
            obstacles: &[],
            speedrun_path: &[(0.20, 0.80), (0.52, 0.50), (0.82, 0.20)],
            nodes: &[
                node("S", "Ogham Village", NodeKind::Door, 0.20, 0.80),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.28, 0.72),
                node("→", "Ogham Manor", NodeKind::Door, 0.82, 0.20),
            ],
        }],
    },
    ZoneInfo {
        act: 1,
        name: "Ogham Manor",
        level: 15,
        speedrun_route: &["Candlemass (+20 Max Life)", "Count Geonor (Act 2)"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Kill Candlemass, the Living Rite",
                Some("+20 Maximum Life"),
                &["candlemass", "rite"],
            ),
            obj(
                QuestKind::Mandatory,
                "b",
                "Kill Count Geonor (Act 1 Boss)",
                Some("Act 2 Geçişi"),
                &["geonor", "count", "manor"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.18, 0.84), (0.16, 0.28), (0.50, 0.14), (0.84, 0.28),
                (0.82, 0.82), (0.50, 0.88),
            ],
            obstacles: &[OBS_MID_L],
            speedrun_path: &[(0.24, 0.82), (0.72, 0.58), (0.50, 0.20)],
            nodes: &[
                node("S", "Manor Ramparts", NodeKind::Door, 0.24, 0.82),
                node("W", "Olası Waypoint", NodeKind::Waypoint, 0.30, 0.74),
                node("a", "Candlemass", NodeKind::PassivePoi, 0.72, 0.58),
                node("b", "Count Geonor", NodeKind::Boss, 0.50, 0.20),
            ],
        }],
    },
    // --- ACT 2 ---
    ZoneInfo {
        act: 2,
        name: "Keth",
        level: 21,
        speedrun_route: &["Kabala (+2 Passive)", "The Lost City"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Kill Kabala, Constrictor Queen",
                Some("+2 Passive Skill Points"),
                &["kabala", "keth"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter The Lost City",
                None,
                &["lost city"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.14, 0.82), (0.18, 0.24), (0.54, 0.14), (0.86, 0.22),
                (0.84, 0.78), (0.46, 0.88),
            ],
            obstacles: &[OBS_MID_L, OBS_MID_R],
            speedrun_path: &[(0.20, 0.80), (0.64, 0.52), (0.80, 0.22)],
            nodes: &[
                node("S", "Caravan", NodeKind::Waypoint, 0.20, 0.80),
                node("a", "Kabala", NodeKind::PassivePoi, 0.64, 0.52),
                node("→", "The Lost City", NodeKind::Door, 0.80, 0.22),
            ],
        }],
    },
    ZoneInfo {
        act: 2,
        name: "Deshar",
        level: 28,
        speedrun_route: &["Final Letter (+2 Passive)", "Path of Mourning"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Find Final Letter (Shambrin)",
                Some("+2 Passive Skill Points"),
                &["letter", "deshar"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter Path of Mourning",
                None,
                &["mourning", "spires"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.16, 0.82), (0.14, 0.28), (0.50, 0.16), (0.84, 0.20),
                (0.86, 0.76), (0.48, 0.86),
            ],
            obstacles: &[OBS_ISLAND_2],
            speedrun_path: &[(0.22, 0.80), (0.68, 0.60), (0.80, 0.22)],
            nodes: &[
                node("S", "Caravan", NodeKind::Waypoint, 0.22, 0.80),
                node("a", "Final Letter", NodeKind::PassivePoi, 0.68, 0.60),
                node("→", "Path of Mourning", NodeKind::Door, 0.80, 0.22),
            ],
        }],
    },
    ZoneInfo {
        act: 2,
        name: "The Spires of Deshar",
        level: 30,
        speedrun_route: &["Garukhan Shrine (+10% Light Res)", "Tor Gul"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Sisters of Garukhan Shrine",
                Some("+10% Lightning Resistance"),
                &["garukhan", "shrine", "sisters"],
            ),
            obj(
                QuestKind::Mandatory,
                "b",
                "Kill Tor Gul, the Defiler",
                None,
                &["tor gul", "spires"],
            ),
        ],
        layouts: &[
            ZoneLayout {
                outline: &[
                    (0.10, 0.54), (0.28, 0.34), (0.50, 0.24), (0.76, 0.32),
                    (0.90, 0.50), (0.72, 0.72), (0.44, 0.76), (0.22, 0.68),
                ],
                obstacles: &[OBS_ISLAND_2, OBS_MID_L],
                speedrun_path: &[(0.14, 0.54), (0.46, 0.48), (0.62, 0.38), (0.84, 0.48)],
                nodes: &[
                    node("S", "Path of Mourning", NodeKind::Door, 0.14, 0.54),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.22, 0.52),
                    node("a", "Garukhan Shrine", NodeKind::PassivePoi, 0.46, 0.48),
                    node("b", "Tor Gul", NodeKind::Boss, 0.84, 0.48),
                ],
            },
            ZoneLayout {
                outline: &[
                    (0.12, 0.68), (0.22, 0.30), (0.54, 0.20), (0.86, 0.36),
                    (0.88, 0.66), (0.52, 0.80), (0.24, 0.78),
                ],
                obstacles: &[OBS_MID_R],
                speedrun_path: &[(0.18, 0.64), (0.48, 0.52), (0.82, 0.44)],
                nodes: &[
                    node("S", "Path of Mourning", NodeKind::Door, 0.18, 0.64),
                    node("W", "Olası Waypoint", NodeKind::Waypoint, 0.26, 0.60),
                    node("a", "Garukhan Shrine", NodeKind::PassivePoi, 0.48, 0.52),
                    node("b", "Tor Gul", NodeKind::Boss, 0.82, 0.44),
                ],
            },
        ],
    },
    // --- ACT 3 ---
    ZoneInfo {
        act: 3,
        name: "Jungle Ruins",
        level: 34,
        speedrun_route: &["Mighty Silverfist (+2 Passive)", "Venom Crypts", "Infested Barrens"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Kill Mighty Silverfist",
                Some("+2 Passive Skill Points"),
                &["silverfist", "jungle"],
            ),
            obj(
                QuestKind::PassiveOrPerm,
                "b",
                "Enter The Venom Crypts",
                Some("Kalıcı Stat Seçimi"),
                &["venom", "crypts"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter Infested Barrens",
                None,
                &["barrens", "infested"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.14, 0.82), (0.16, 0.24), (0.54, 0.14), (0.86, 0.20),
                (0.86, 0.76), (0.48, 0.86),
            ],
            obstacles: &[OBS_MID_L, OBS_MID_R],
            speedrun_path: &[(0.20, 0.80), (0.42, 0.44), (0.76, 0.58), (0.80, 0.20)],
            nodes: &[
                node("S", "Ziggurat", NodeKind::Door, 0.20, 0.80),
                node("a", "Silverfist", NodeKind::PassivePoi, 0.42, 0.44),
                node("b", "Venom Crypts", NodeKind::Door, 0.76, 0.58),
                node("→", "Infested Barrens", NodeKind::Door, 0.80, 0.20),
            ],
        }],
    },
    ZoneInfo {
        act: 3,
        name: "The Azak Bog",
        level: 37,
        speedrun_route: &["Ignagduk (+30 Spirit)"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Kill Ignagduk, the Bog Witch",
                Some("+30 Spirit"),
                &["ignagduk", "bog", "azak"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.16, 0.82), (0.16, 0.28), (0.54, 0.14), (0.84, 0.20),
                (0.84, 0.76), (0.46, 0.86),
            ],
            obstacles: &[OBS_ISLAND_2],
            speedrun_path: &[(0.20, 0.80), (0.78, 0.22)],
            nodes: &[
                node("S", "Infested Barrens", NodeKind::Door, 0.20, 0.80),
                node("a", "Ignagduk", NodeKind::PassivePoi, 0.78, 0.22),
            ],
        }],
    },
    ZoneInfo {
        act: 3,
        name: "Aggorat",
        level: 43,
        speedrun_route: &["Blood Altar (+2 Passive)", "The Black Chambers"],
        objectives: &[
            obj(
                QuestKind::PassiveOrPerm,
                "a",
                "Sacrificial Heart on Altar",
                Some("+2 Passive Skill Points"),
                &["heart", "altar", "aggorat"],
            ),
            obj(
                QuestKind::Mandatory,
                "→",
                "Enter The Black Chambers",
                None,
                &["black chambers"],
            ),
        ],
        layouts: &[ZoneLayout {
            outline: &[
                (0.14, 0.82), (0.16, 0.24), (0.50, 0.14), (0.86, 0.20),
                (0.86, 0.76), (0.48, 0.86),
            ],
            obstacles: &[OBS_MID_L, OBS_MID_R],
            speedrun_path: &[(0.20, 0.80), (0.52, 0.48), (0.82, 0.20)],
            nodes: &[
                node("S", "Utzaal", NodeKind::Door, 0.20, 0.80),
                node("a", "Blood Altar", NodeKind::PassivePoi, 0.52, 0.48),
                node("→", "Black Chambers", NodeKind::Door, 0.82, 0.20),
            ],
        }],
    },
];

pub fn find_zone(name: &str) -> Option<&'static ZoneInfo> {
    let target = name.trim().to_lowercase();
    CAMPAIGN_ZONES.iter().find(|z| z.name.to_lowercase() == target)
}

pub fn is_town_zone(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    low.contains("encampment")
        || low.contains("caravan")
        || low.contains("hideout")
        || low.contains("refuge")
        || low.contains("kingsmarch")
        || low == "oriath"
        || low.contains("oriath docks")
}

/// PoE 2 `Client.txt` içinden "You have entered <Zone>.",
/// `[SCENE] Set Source [<Zone>]` veya `Generating level <N> area "<area_id>"` satırını çeker.
pub fn parse_entered_zone(line: &str) -> Option<String> {
    let marker = "You have entered ";
    if let Some(idx) = line.find(marker) {
        let rest = line[idx + marker.len()..].trim();
        let zone = rest.strip_suffix('.').unwrap_or(rest).trim();
        if !zone.is_empty() {
            return Some(zone.to_string());
        }
    }
    let scene_marker = "[SCENE] Set Source [";
    if let Some(idx) = line.find(scene_marker) {
        let rest = &line[idx + scene_marker.len()..];
        if let Some(end) = rest.find(']') {
            let zone = rest[..end].trim();
            let low = zone.to_lowercase();
            let is_non_zone = zone.is_empty()
                || zone == "(null)"
                || low.starts_with("act ")
                || low == "character select"
                || low == "login"
                || low == "main menu";
            if !is_non_zone {
                return Some(zone.to_string());
            }
        }
    }
    let gen_marker = " area \"";
    if line.contains("Generating level ") {
        if let Some(idx) = line.find(gen_marker) {
            let rest = &line[idx + gen_marker.len()..];
            if let Some(end) = rest.find('"') {
                let area_id = &rest[..end];
                if let Some(name) = crate::layout_assets::area_id_to_name(area_id) {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

/// Yaygın PoE 2 `Client.txt` kurulum yollarını ve tüm sürücü harflerini tarar.
pub fn find_client_txt() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("POE2_CLIENT_LOG") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let fixed = [
        r"C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"C:\Program Files\Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile 2\logs\Client.txt",
        r"C:\Program Files\Grinding Gear Games\Path of Exile 2\logs\Client.txt",
    ];
    for p in fixed {
        let pb = Path::new(p);
        if pb.is_file() {
            return Some(pb.to_path_buf());
        }
    }
    // Tüm sürücü harflerinde (C..Z) SteamLibrary / Games / PoE2 klasörlerini tara
    let suffixes = [
        r"SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"Games\Path of Exile 2\logs\Client.txt",
        r"Path of Exile 2\logs\Client.txt",
        r"Grinding Gear Games\Path of Exile 2\logs\Client.txt",
    ];
    for letter in b'C'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        if !Path::new(&root).exists() {
            continue;
        }
        for suf in suffixes {
            let cand = Path::new(&root).join(suf);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Köşe minimap görüntüsündeki mavi-gri duvar konturlarını analiz ederek `(layout_idx, güven_skoru)` döner.
/// `Tab` haritası açıksa veya yeterli kontur yoksa `None` döner.
pub fn detect_best_layout_scored(zone: &ZoneInfo, minimap: &image::RgbImage) -> Option<(usize, f32)> {
    if zone.layouts.len() <= 1 {
        return Some((0, 1.0));
    }
    let (w, h) = (minimap.width().max(1) as f32, minimap.height().max(1) as f32);
    let mut sum_x = 0.0f32;
    let mut sum_y = 0.0f32;
    let mut count = 0u32;

    for (x, y, px) in minimap.enumerate_pixels() {
        let [r, g, b] = px.0;
        let lum = (r as u16 + g as u16 + b as u16) / 3;
        // PoE 2 minimap kontur çizgileri açık mavi-gri tondadır (orman/zemin dokusunu eler)
        if (95..=230).contains(&lum) && b >= r && (b - r) >= 6 && (b as i16 - g as i16).abs() <= 35 {
            sum_x += (x as f32 / w) - 0.5;
            sum_y += (y as f32 / h) - 0.5;
            count += 1;
        }
    }

    if count < 45 {
        return None;
    }
    let vx = sum_x / count as f32;
    let vy = sum_y / count as f32;

    let mut best_idx = 0;
    let mut best_score = f32::NEG_INFINITY;
    for (idx, lay) in zone.layouts.iter().enumerate() {
        if lay.speedrun_path.len() < 2 {
            continue;
        }
        let (x0, y0) = lay.speedrun_path[0];
        let (x1, y1) = lay.speedrun_path[lay.speedrun_path.len() - 1];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let score = (dx / len) * vx + (dy / len) * vy;
        if score > best_score {
            best_score = score;
            best_idx = idx;
        }
    }
    Some((best_idx, best_score))
}

/// Sağdaki oyun görev metnine göre bölgedeki aktif görev adımının indeksini döner.
/// Önceki adımlar tamamlanmış kabul edilir; eşleşme yoksa 0 döner.
pub fn active_objective_index(zone: &ZoneInfo, active_quest_text: &str) -> usize {
    let qlow = active_quest_text.to_lowercase();
    if qlow.is_empty() || zone.objectives.is_empty() {
        return 0;
    }
    // En ileri eşleşen adımı seç (ilerleme geriye gitmesin)
    for (i, obj) in zone.objectives.iter().enumerate().rev() {
        if obj.quest_keywords.iter().any(|kw| qlow.contains(kw)) {
            return i;
        }
    }
    0
}

/// Aktif bölge, seçili layout, görev seçimi ve (varsa) tahmini oyuncu konumuna göre ekran üstü yön oku vektörünü üretir.
pub fn compute_guide_direction_from_pos(
    zone: &ZoneInfo,
    layout_idx: usize,
    active_quest_text: &str,
    min_obj_idx: usize,
    override_obj_idx: Option<usize>,
    rot: u8,
    flip_x: bool,
    est_player_pos: Option<(f32, f32)>,
) -> Option<(f32, f32, String)> {
    if is_town_zone(zone.name) {
        return None;
    }
    let layout = zone.layouts.get(layout_idx).or_else(|| zone.layouts.first())?;
    let raw_start = layout.speedrun_path.first().copied().unwrap_or((0.2, 0.8));

    let ocr_idx = active_objective_index(zone, active_quest_text);
    let active_idx = override_obj_idx
        .unwrap_or_else(|| ocr_idx.max(min_obj_idx))
        .min(zone.objectives.len().saturating_sub(1));
    let target_node = zone.objectives.get(active_idx).and_then(|obj| {
        layout
            .nodes
            .iter()
            .find(|n| n.marker == obj.marker && n.marker != "S")
    });
    let target = target_node.or_else(|| {
        layout
            .nodes
            .iter()
            .find(|n| n.marker != "S" && n.marker != "x")
    })?;

    let xform = |mut x: f32, mut y: f32| -> (f32, f32) {
        if flip_x {
            x = 1.0 - x;
        }
        for _ in 0..(rot % 4) {
            let ox = x;
            x = 1.0 - y;
            y = ox;
        }
        (x, y)
    };

    let (sx, sy) = est_player_pos.unwrap_or_else(|| xform(raw_start.0, raw_start.1));
    let (tx, ty) = xform(target.x, target.y);
    let dx = tx - sx;
    let dy = ty - sy;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-4 {
        return None;
    }
    let label = zone
        .objectives
        .get(active_idx)
        .map(|o| o.text)
        .unwrap_or(target.label);
    Some((dx / len, dy / len, label.to_string()))
}

/// Aktif bölge, seçili layout ve sağdaki görev metnine göre ekran üstü yön oku vektörünü üretir.
#[allow(dead_code)]
pub fn compute_guide_direction(
    zone: &ZoneInfo,
    layout_idx: usize,
    active_quest_text: &str,
    min_obj_idx: usize,
    rot: u8,
    flip_x: bool,
) -> Option<(f32, f32, String)> {
    compute_guide_direction_from_pos(
        zone,
        layout_idx,
        active_quest_text,
        min_obj_idx,
        None,
        rot,
        flip_x,
        None,
    )
}

/// Normalize yön vektörünü 8 yönlü pusula bilgisine çevirir: `(Ad, Ok, Kısaltma)`.
pub fn compass_bearing(dx: f32, dy: f32) -> (&'static str, &'static str, &'static str) {
    // Ekran koordinatı: +x sağ (Doğu), -y yukarı (Kuzey)
    let angle = (-dy).atan2(dx).to_degrees(); // -180..180, 0=Doğu, 90=Kuzey
    if (-22.5..=22.5).contains(&angle) {
        ("Doğu", "→", "D")
    } else if (22.5..=67.5).contains(&angle) {
        ("Kuzeydoğu", "↗", "KD")
    } else if (67.5..=112.5).contains(&angle) {
        ("Kuzey", "↑", "K")
    } else if (112.5..=157.5).contains(&angle) {
        ("Kuzeybatı", "↖", "KB")
    } else if (-67.5..=-22.5).contains(&angle) {
        ("Güneydoğu", "↘", "GD")
    } else if (-112.5..=-67.5).contains(&angle) {
        ("Güney", "↓", "G")
    } else if (-157.5..=-112.5).contains(&angle) {
        ("Güneybatı", "↙", "GB")
    } else {
        ("Batı", "←", "B")
    }
}

pub fn parse_level_up(line: &str) -> Option<(String, u32)> {
    // Örn: "2025/12/06 20:40:12 ... [INFO Client 1234] : Ogus (Monk) is now level 42"
    let marker = " is now level ";
    let idx = line.find(marker)?;
    let before = line[..idx].trim();
    let after = line[idx + marker.len()..].trim();
    let lvl: u32 = after
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|s| s.parse().ok())?;
    let name_part = before.rsplit(':').next().unwrap_or(before).trim();
    let char_name = name_part
        .split('(')
        .next()
        .unwrap_or(name_part)
        .trim()
        .to_string();
    Some((char_name, lvl))
}

#[derive(Debug, Default)]
pub struct ClientLogEvents {
    pub latest_zone: Option<String>,
    pub latest_level_up: Option<(String, u32)>,
}

pub struct ClientLogTailer {
    path: Option<PathBuf>,
    pos: u64,
}

impl ClientLogTailer {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut tailer = Self { path, pos: 0 };
        tailer.seek_near_end();
        tailer
    }

    pub fn set_path(&mut self, path: Option<PathBuf>) {
        if self.path != path {
            self.path = path;
            self.pos = 0;
            self.seek_near_end();
        }
    }

    fn seek_near_end(&mut self) {
        let Some(p) = &self.path else { return };
        let Ok(meta) = std::fs::metadata(p) else { return };
        self.pos = meta.len().saturating_sub(32 * 1024);
    }

    pub fn poll_latest_zone(&mut self) -> Option<String> {
        self.poll_events().latest_zone
    }

    pub fn poll_events(&mut self) -> ClientLogEvents {
        let mut ev = ClientLogEvents::default();
        let Some(p) = self.path.as_ref() else { return ev };
        let Ok(mut file) = File::open(p) else { return ev };
        let Ok(meta) = file.metadata() else { return ev };
        let len = meta.len();
        if len < self.pos {
            self.pos = 0;
        }
        if len == self.pos {
            return ev;
        }
        if file.seek(SeekFrom::Start(self.pos)).is_err() {
            return ev;
        }
        let mut raw = Vec::new();
        if file.read_to_end(&mut raw).is_err() {
            return ev;
        }
        self.pos += raw.len() as u64;
        let buf = String::from_utf8_lossy(&raw);

        for line in buf.lines() {
            if let Some(z) = parse_entered_zone(line) {
                ev.latest_zone = Some(z);
            }
            if let Some(lv) = parse_level_up(line) {
                ev.latest_level_up = Some(lv);
            }
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_client_txt_zone_line() {
        let line = "2025/12/06 20:40:12 12345678 cff9456b [INFO Client 1234] : You have entered Clearfell.";
        assert_eq!(parse_entered_zone(line).as_deref(), Some("Clearfell"));
        let gen = r#"2025/12/06 20:40:10 12345 [DEBUG Client 1] Generating level 4 area "G1_4" with seed 12345"#;
        assert_eq!(parse_entered_zone(gen).as_deref(), Some("The Grelwood"));
        let scene = "2026/12/10 22:47:07 301562765 [INFO Client 21840] [SCENE] Set Source [Cemetery of the Eternals]";
        assert_eq!(parse_entered_zone(scene).as_deref(), Some("Cemetery of the Eternals"));
        let scene_null = "2026/12/10 22:47:07 301562765 [INFO Client 21840] [SCENE] Set Source [(null)]";
        assert_eq!(parse_entered_zone(scene_null), None);
    }

    #[test]
    fn finds_known_campaign_zone_with_polygons() {
        let z = find_zone("clearfell").unwrap();
        assert_eq!(z.name, "Clearfell");
        assert!(z.layouts.len() >= 3);
        assert!(z.layouts[0].outline.len() >= 4);
        assert!(!z.speedrun_route.is_empty());
    }
}
