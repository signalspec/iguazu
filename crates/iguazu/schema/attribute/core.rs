use ecow::EcoString;
use jiff::ZonedDateTime;
use strum::{EnumString, IntoStaticStr};

use crate::{schema::{Entity, Field}, time::Time};
use super::{ Attribute, string_attribute };

pub const ROLE: Attribute<Role> = Attribute::named("core:role");
pub const TEXT: Attribute<EcoString> = Attribute::named("core:text");

pub const TIME_RATE: Attribute<f64> = Attribute::named("time:rate");
pub const TIME_POINT: Attribute<EcoString> = Attribute::named("time:point");
pub const TIME_SPAN: Attribute<EcoString> = Attribute::named("time:span");
pub const TIME_TICK: Attribute<f64> = Attribute::named("time:tick");
pub const TIME_EPOCH: Attribute<ZonedDateTime> = Attribute::named("time:epoch");
pub const TIME_DISPLAY: Attribute<TimeDisplay> = Attribute::named("time:display");

pub const NUMBER_MIN: Attribute<f64> = Attribute::named("number:min");
pub const NUMBER_MAX: Attribute<f64> = Attribute::named("number:max");
pub const NUMBER_SCALE: Attribute<f64> = Attribute::named("number:scale");
pub const NUMBER_OFFSET: Attribute<f64> = Attribute::named("number:offset");

pub const FREQ_CENTER: Attribute<f64> = Attribute::named("freq:center");

/// Expected / requested capture length in seconds
pub const CAPTURE_LENGTH: Attribute<f64> = Attribute::named("capture:length");

#[derive(Clone, Copy, Debug, IntoStaticStr, EnumString, PartialEq, Eq)]
#[strum(serialize_all = "snake_case")]
pub enum Role {
    /// Group where children represent time-aligned columns
    Record,

    /// Group where children represent independent series captured
    /// simultaneously, but not necessarily sampled at the same rate
    Capture,

    /// Tuple of (re, im) as a complex number
    Complex,
}

string_attribute!(Role);

#[derive(Clone, Copy, Debug, IntoStaticStr, EnumString)]
#[strum(serialize_all = "snake_case")]
pub enum TimeDisplay {
    /// ISO 8601 / RFC 3339 absolute timestamp
    Iso,

    /// Relative to epoch in HH:MM:SS.sss format
    Relative,

    /// Raw integer ticks
    Raw,
}

string_attribute!(TimeDisplay);

impl<D, S> Entity<D, S> {
    pub fn time_rate(&self) -> Option<f64> {
        self.attribute(TIME_RATE)
    }

    pub fn time_rate_as_period(&self) -> Option<Time> {
        self.time_rate().and_then(Time::period_float)
    }

    pub fn time_point(&self) -> Option<EcoString> {
        self.attribute(TIME_POINT)
    }

    pub fn time_span(&self) -> Option<EcoString> {
        self.attribute(TIME_SPAN)
    }

    pub fn time_epoch(&self) -> Option<ZonedDateTime> {
        if let Some(epoch) = self.attribute(TIME_EPOCH) {
            Some(epoch)
        } else if let Some(field) = self.time_point() {
            self.child(&field)?.time_epoch()
        } else if let Some(field) = self.time_span() {
            self.child(&field)?.time_epoch()
        } else {
            None
        }
    }

    pub fn text(&self) -> Option<EcoString> {
        self.attribute(TEXT)
    }
}

impl Field {
    pub fn time_rate(&self) -> Option<f64> {
        self.attribute(TIME_RATE)
    }

    pub fn time_rate_as_period(&self) -> Option<Time> {
        self.time_rate().and_then(Time::period_float)
    }

    pub fn time_tick(&self) -> Option<f64> {
        self.attribute(TIME_TICK).filter(|t| *t > 0.0)
    }

    pub fn time_tick_as_period(&self) -> Option<Time> {
        self.time_tick().and_then(Time::period_float)
    }

    pub fn time_epoch(&self) -> Option<ZonedDateTime> {
        self.attribute(TIME_EPOCH)
    }

    pub fn time_display(&self) -> TimeDisplay {
        self.attribute(TIME_DISPLAY).unwrap_or({
            if self.time_rate().is_none() {
                TimeDisplay::Raw
            } else if self.time_epoch().is_none() {
                TimeDisplay::Relative
            } else {
                TimeDisplay::Iso
            }
        })
    }

    pub fn number_scale(&self) -> f64 {
        self.attribute(NUMBER_SCALE).unwrap_or(1.0)
    }

    pub fn number_offset(&self) -> f64 {
        self.attribute(NUMBER_OFFSET).unwrap_or(0.0)
    }

    pub fn number_min(&self) -> Option<f64> {
        self.attribute(NUMBER_MIN)
    }

    pub fn number_max(&self) -> Option<f64> {
        self.attribute(NUMBER_MAX)
    }

    pub fn number_range(&self) -> Option<(f64, f64)> {
        Some((self.attribute(NUMBER_MIN)?, self.attribute(NUMBER_MAX)?))
    }

    pub fn text(&self) -> Option<EcoString> {
        self.attribute(TEXT)
    }
}
