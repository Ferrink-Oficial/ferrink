//! Unicode Bidirectional Algorithm (UAX #9) helpers for inline line reordering.

use std::ops::Range;

use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

use crate::styles::TextDirection;

/// A contiguous run of logical text in visual left-to-right order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualRunRange {
    pub byte_range: Range<usize>,
    pub level: Level,
}

impl VisualRunRange {
    pub fn is_rtl(&self) -> bool {
        self.level.is_rtl()
    }
}

/// Returns `true` if `text` contains any strong RTL character or explicit RTL control.
pub fn contains_rtl(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            bidi_class(ch),
            BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
        )
    })
}

/// Maps CSS/HTML declared direction to an optional UAX #9 base paragraph level.
pub fn base_level_from_direction(direction: TextDirection) -> Option<Level> {
    match direction {
        TextDirection::Ltr => Some(Level::ltr()),
        TextDirection::Rtl => Some(Level::rtl()),
        TextDirection::Auto => None,
    }
}

/// Computes the resolved paragraph level and visual left-to-right run ranges for a single line.
pub fn visual_text_runs(text: &str, direction: TextDirection) -> (Level, Vec<VisualRunRange>) {
    if text.is_empty() {
        let level = base_level_from_direction(direction).unwrap_or_else(Level::ltr);
        return (level, Vec::new());
    }

    let bidi = BidiInfo::new(text, base_level_from_direction(direction));
    let Some(para) = bidi.paragraphs.first() else {
        let level = base_level_from_direction(direction).unwrap_or_else(Level::ltr);
        return (level, Vec::new());
    };

    let para_level = para.level;
    let (_levels, runs) = bidi.visual_runs(para, 0..text.len());
    let visual = runs
        .into_iter()
        .filter(|range| !range.is_empty())
        .map(|byte_range| {
            let level = bidi
                .levels
                .get(byte_range.start)
                .copied()
                .unwrap_or(para_level);
            VisualRunRange { byte_range, level }
        })
        .collect();
    (para_level, visual)
}
