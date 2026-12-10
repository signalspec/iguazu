use core::fmt;
use std::{fmt::{Formatter, Write}, time::Duration};
use ecow::EcoString;
use jiff::ZonedDateTime;

use crate::{schema::{BitField, MustBeZero, Field, FieldKind, attribute::core::TimeDisplay}, time::Time};
pub struct TextFormat(Vec<Element>);

enum Element {
    Literal(EcoString),
    Bin(BitField),
    Hex(BitField),
    Character,
    Unsigned { field: BitField, offset: f64, scale: f64 },
    Signed { field: BitField, offset: f64, scale: f64 },
    Float32,
    Float64,
    TimestampAbsolute { epoch: ZonedDateTime, period: Time },
    TimestampRelative { period: Time },
    Enum { tag: BitField, inner: Vec<TextFormat> },
}

impl TextFormat {
    pub fn literal(s: &str) -> TextFormat {
        TextFormat(vec![Element::Literal(s.into())])
    }

    pub fn new(spec: &Field) -> TextFormat {
        fn inner(components: &mut Vec<Element>, spec: &Field) {
            if let Some(text) = spec.text() {
                parse(components, spec, text)
            } else {
                this(components, spec)
            }
        }

        fn parse(components: &mut Vec<Element>, spec: &Field, text: EcoString) {
            let mut text = text.as_str();
            while let Some((before, rest)) = text.split_once('{') {
                if !before.is_empty() {
                    components.push(Element::Literal(before.replace("}}", "}").into()));
                }

                if let Some(rest) = rest.strip_prefix('{') {
                    components.push(Element::Literal("{".into()));
                    text = rest;
                } else if let Some((key, rest)) = rest.split_once('}') {
                    if key.is_empty() {
                        this(components, spec);
                    } else if let Some(child) = spec.child(key) {
                        inner(components, child);
                    } else {
                        // unknown key
                        components.push(Element::Literal("‽".into()));
                    }
                    text = rest;
                } else {
                    text = rest;
                    // unmatched '}'
                }
            }

            if !text.is_empty() {
                components.push(Element::Literal(text.replace("}}", "}").into()));
            }
        }

        fn this(components: &mut Vec<Element>, spec: &Field) {
            match spec.kind {
                FieldKind::Null => {}
                FieldKind::Bits(f) => {
                    if f.width() <= 8 {
                        components.push(Element::Bin(f))
                    } else {
                        components.push(Element::Hex(f))
                    }
                }
                FieldKind::Int(field) => {
                    // TODO: precision
                    let offset = spec.number_offset();
                    let scale = spec.number_scale();
                    components.push(Element::Unsigned { field, offset, scale })
                }
                FieldKind::Signed(field) => {
                    // TODO: precision
                    let offset = spec.number_offset();
                    let scale = spec.number_scale();
                    components.push(Element::Signed { field, offset, scale })
                }
                FieldKind::Timestamp { pos: MustBeZero } => {
                    match spec.time_display() {
                        TimeDisplay::Iso => {
                            if let Some(epoch) = spec.time_epoch() && let Some(period) = spec.time_rate_as_period() {
                                components.push(Element::TimestampAbsolute { epoch, period })
                            } else {
                                components.push(Element::Literal("‽".into()))
                            }
                        }
                        TimeDisplay::Relative => {
                            if let Some(period) = spec.time_rate_as_period() {
                                components.push(Element::TimestampRelative { period });
                            } else {
                                components.push(Element::Literal("‽".into()))
                            }
                        }
                        TimeDisplay::Raw => {
                            components.push(Element::Literal("+".into()));
                            components.push(Element::Unsigned { field: BitField::U64, offset: 0.0, scale: 1.0 });
                        }
                    }
                }
                FieldKind::Float32 { pos: MustBeZero } => {
                    // TODO: precision
                    components.push(Element::Float32)
                }
                FieldKind::Float64 { pos: MustBeZero } => {
                    // TODO: precision
                    components.push(Element::Float64)
                }
                FieldKind::Enum { tag, ref values, ref variants } => {
                    let inner = values.iter()
                        .map(|v| {
                            if let Some(variant) = variants.get(v) {
                                TextFormat::new(variant)
                            } else {
                                TextFormat::literal(v)
                            }
                        })
                        .collect();
                    components.push(Element::Enum { tag, inner });
                }
                FieldKind::Character { pos: MustBeZero } => {
                    components.push(Element::Character);
                }
                FieldKind::BitStruct { .. } => {}
            }
        }

        let mut components = Vec::new();
        inner(&mut components, spec);
        TextFormat(components)
    }

    pub fn write(&self, fmt: &mut impl Write, val: u64) -> fmt::Result {
        for e in &self.0 {
            match *e {
                Element::Literal(ref s) => write!(fmt, "{}", s)?,
                Element::Bin(field) => {
                    write!(fmt, "{:0width$b}", field.zext(val), width = field.width() as usize)?
                }
                Element::Hex(field) => {
                    write!(fmt, "{:0width$x}", field.zext(val), width = field.width() as usize / 4)?
                }
                Element::Unsigned { field, scale, offset } => {
                    let i = field.zext(val);
                    write!(fmt, "{}", (i as f64) * scale + offset)?
                }
                Element::Character => {
                    write!(fmt, "{}", (val as u8).escape_ascii())?;
                }
                Element::Signed { field, scale, offset } => {
                    let s = field.sext(val);
                    write!(fmt, "{}", (s as f64) * scale + offset)?;
                }
                Element::Float32 => {
                    write!(fmt, "{}", f32::from_bits(val as u32))?;
                }
                Element::Float64 => {
                    write!(fmt, "{}", f64::from_bits(val))?;
                }
                Element::TimestampAbsolute { ref epoch, period  } => {
                    let d = Duration::try_from((val as i128) * period).ok();
                    if let Some(t) = d.and_then(|d| epoch.checked_add(d).ok()) {
                        write!(fmt, "{}", t)?;
                    } else {
                        write!(fmt, "‽")?;
                    }
                }
                Element::TimestampRelative { period } => {
                    let d = val as i128 * period;
                    write!(fmt, "{}", d.format_fixed(period))?;
                }
                Element::Enum { tag, ref inner } => {
                    let tag = tag.zext(val);
                    if let Some(e) = inner.get(tag as usize) {
                        e.write(fmt, val)?;
                    } else {
                        write!(fmt, "‽")?;
                    }
                }
            }
        }

        Ok(())
    }

    pub fn format<'a>(&'a self, val: u64) -> FormatValue<'a> {
        FormatValue(self, val)
    }
}

pub struct FormatValue<'a>(pub &'a TextFormat, pub u64);

impl std::fmt::Display for FormatValue<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.write(f, self.1)
    }
}

#[test]
fn test_textformat() {
    use crate::schema::attribute;
    use indexmap::indexmap;

    assert_eq!(
        TextFormat::new(&Field::bits(BitField::new(0, 4).unwrap())).format(0b10).to_string(),
        "0010"
    );

    assert_eq!(
        TextFormat::new(&Field::new(FieldKind::Int(BitField::U8))).format(123).to_string(),
        "123"
    );

    assert_eq!(
        TextFormat::new(&Field::new(FieldKind::Int(BitField::U8)).with_attribute(attribute::core::NUMBER_SCALE, 0.01)).format(123).to_string(),
        "1.23"
    );

    assert_eq!(
        TextFormat::new(&Field::new(FieldKind::Signed(BitField::U8))).format(-123i8 as u8 as u64).to_string(),
        "-123"
    );

    assert_eq!(
        TextFormat::new(&Field::new(FieldKind::Float32 { pos: MustBeZero })).format(3333.25f32.to_bits() as u64).to_string(),
        "3333.25"
    );

    assert_eq!(
        TextFormat::new(
            &Field::new(
                FieldKind::BitStruct { children: indexmap! {
                    "a".into() => Field::new(FieldKind::Bits(BitField::new(0, 2).unwrap())),
                    "b".into() => Field::new(FieldKind::Bits(BitField::new(2, 3).unwrap())),
                }}
            ).with_attribute(attribute::core::TEXT, "test({b}, {a})".into())
        ).format(0b10111).to_string(),
        "test(101, 11)"
    );

    assert_eq!(
        TextFormat::new(&Field::new(FieldKind::Enum {
            tag: BitField::new(0, 2).unwrap(),
            values: vec!["a".into(), "b".into(), "c".into()],
            variants: Default::default(),
        })).format(1).to_string(),
        "b"
    );

    let f = TextFormat::new(
        &Field::new(
            FieldKind::Enum {
                tag: BitField::new(0, 1).unwrap(),
                values: vec!["a".into(), "b".into()],
                variants: indexmap! {
                    "b".into() => Field::new(FieldKind::Bits(BitField::new(1, 2).unwrap())),
                },
            }
        ).with_attribute(attribute::core::TEXT, "e:{}".into())
    );

    assert_eq!(f.format(0b000).to_string(), "e:a");
    assert_eq!(f.format(0b001).to_string(), "e:00");
    assert_eq!(f.format(0b101).to_string(), "e:10");
}
