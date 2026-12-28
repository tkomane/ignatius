//! Semantic theme tokens.
//!
//! Widgets ask for meaning - `Token::Danger`, `Token::EnvironmentProduction` -
//! never for a colour. Swapping a theme therefore cannot change what a widget
//! means, and a token that a theme forgets is a compile error rather than an
//! invisible element.
//!
//! Colour is always supplementary. Every state that a token colours is also
//! stated in words somewhere on screen, so the interface survives `NO_COLOR`, a
//! monochrome terminal, and colour-blind vision.

use crate::config::ThemeChoice;
use ratatui::style::{Color, Modifier, Style};

mod custom;
pub use custom::{
    ThemeCycleError, ThemeDefinition, ThemeRefusal, ThemeSelection, ValidatedCustomPalette,
    ValidatedThemes, lower_theme_inputs,
};

/// The OSC 11 query sequence requesting the terminal background colour: `ESC ] 1 1 ; ? BEL`.
pub const OSC11_QUERY: &[u8] = b"\x1b]11;?\x07";

/// Parses an OSC 11 reply reporting the terminal background colour.
///
/// Accepts replies of the shape `ESC ] 1 1 ; r g b : RRRR / GGGG / BBBB` terminated
/// by BEL (`\x07`) or ST (`\x1b\\`). Components are 1 to 4 hex digits each, scaled
/// to 8 bits by their own width. Noise preceding the sequence is ignored.
#[must_use]
pub fn parse_osc11_reply(bytes: &[u8]) -> Option<Rgb> {
    const PREFIX: &[u8] = b"\x1b]11;rgb:";
    let start = bytes.windows(PREFIX.len()).position(|w| w == PREFIX)?;
    let rest = &bytes[start + PREFIX.len()..];

    let mut end = None;
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == b'\x07' {
            end = Some(i);
            break;
        }
        if rest[i] == b'\x1b' && i + 1 < rest.len() && rest[i + 1] == b'\\' {
            end = Some(i);
            break;
        }
        i += 1;
    }
    let end = end?;
    let payload = &rest[..end];

    let parts: Vec<&[u8]> = payload.split(|&b| b == b'/').collect();
    if parts.len() != 3 {
        return None;
    }
    let r = parse_osc11_channel(parts[0])?;
    let g = parse_osc11_channel(parts[1])?;
    let b = parse_osc11_channel(parts[2])?;
    Some(Rgb(r, g, b))
}

fn parse_osc11_channel(channel: &[u8]) -> Option<u8> {
    let len = channel.len();
    if !(1..=4).contains(&len) || !channel.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let s = std::str::from_utf8(channel).ok()?;
    let val = u32::from_str_radix(s, 16).ok()?;
    let max_val = (1u32 << (len * 4)) - 1;
    let scaled = (val * 255 + max_val / 2) / max_val;
    Some(scaled as u8)
}

/// Chooses `Light` or `Dark` built-in theme based on background luminance.
///
/// WCAG relative luminance at or above 0.5 selects `Light`; below selects `Dark`.
#[must_use]
pub fn theme_for_background(background: Rgb) -> ThemeChoice {
    if background.luminance() >= 0.5 {
        ThemeChoice::Light
    } else {
        ThemeChoice::Dark
    }
}

/// Resolves an automatic theme choice from a raw OSC 11 response.
///
/// Returns `(ThemeChoice::Light, Some(rgb))` or `(ThemeChoice::Dark, Some(rgb))` if
/// a valid reply is parsed; otherwise returns `(ThemeChoice::Dark, None)`.
#[must_use]
pub fn resolve_auto_theme(reply: Option<&[u8]>) -> (ThemeChoice, Option<Rgb>) {
    let Some(reply) = reply else {
        return (ThemeChoice::Dark, None);
    };
    if let Some(rgb) = parse_osc11_reply(reply) {
        (theme_for_background(rgb), Some(rgb))
    } else {
        (ThemeChoice::Dark, None)
    }
}

/// A semantic role that the interface needs to express.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Token {
    /// Ordinary background.
    Surface,
    /// Background of a raised or striped area.
    SurfaceAlt,
    /// Background of a pane interior, one elevation above the base.
    SurfacePane,
    /// Background of an overlay, one elevation above a pane.
    SurfaceOverlay,
    /// Primary readable text.
    Text,
    /// Secondary text: hints, units, inactive labels.
    Muted,
    /// Panel borders and rules.
    Border,
    /// The focused pane's border and title.
    Focus,
    /// A completed, successful outcome.
    Success,
    /// Something worth attention that is not an error.
    Warning,
    /// An error or a destructive action.
    Danger,
    /// Neutral informational emphasis.
    Info,
    /// A connection explicitly classified as production.
    EnvironmentProduction,
    /// A connection classified as anything other than production.
    EnvironmentNonProduction,
    /// An open transaction.
    TransactionActive,
    /// A transaction that has failed and needs a rollback.
    TransactionFailed,
    /// A SQL NULL, which must be distinguishable from an empty string.
    NullValue,
    /// The selected row or cell.
    Selection,
    /// Column headers.
    Header,
    /// A SQL keyword in the editor.
    SyntaxKeyword,
    /// A string or dollar-quoted literal in the editor.
    SyntaxLiteral,
    /// A numeric literal in the editor.
    SyntaxNumber,
    /// A comment in the editor.
    SyntaxComment,
    /// A quoted identifier or parameter placeholder in the editor.
    SyntaxIdentifier,
}

impl Token {
    /// Fixed exhaustive palette size.
    pub const COUNT: usize = 24;
    /// Stable slot in Token::ALL order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
    /// Exact canonical configuration key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Surface => "surface",
            Self::SurfaceAlt => "surface-alt",
            Self::SurfacePane => "surface-pane",
            Self::SurfaceOverlay => "surface-overlay",
            Self::Text => "text",
            Self::Muted => "muted",
            Self::Border => "border",
            Self::Focus => "focus",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Danger => "danger",
            Self::Info => "info",
            Self::EnvironmentProduction => "environment-production",
            Self::EnvironmentNonProduction => "environment-non-production",
            Self::TransactionActive => "transaction-active",
            Self::TransactionFailed => "transaction-failed",
            Self::NullValue => "null-value",
            Self::Selection => "selection",
            Self::Header => "header",
            Self::SyntaxKeyword => "syntax-keyword",
            Self::SyntaxLiteral => "syntax-literal",
            Self::SyntaxNumber => "syntax-number",
            Self::SyntaxComment => "syntax-comment",
            Self::SyntaxIdentifier => "syntax-identifier",
        }
    }
    /// Resolves only exact canonical names, with no aliases or trimming.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|token| token.key() == key)
    }

    /// Every token. Used to prove each theme defines all of them.
    pub const ALL: &'static [Self] = &[
        Self::Surface,
        Self::SurfaceAlt,
        Self::SurfacePane,
        Self::SurfaceOverlay,
        Self::Text,
        Self::Muted,
        Self::Border,
        Self::Focus,
        Self::Success,
        Self::Warning,
        Self::Danger,
        Self::Info,
        Self::EnvironmentProduction,
        Self::EnvironmentNonProduction,
        Self::TransactionActive,
        Self::TransactionFailed,
        Self::NullValue,
        Self::Selection,
        Self::Header,
        Self::SyntaxKeyword,
        Self::SyntaxLiteral,
        Self::SyntaxNumber,
        Self::SyntaxComment,
        Self::SyntaxIdentifier,
    ];
}

/// An RGB colour, kept as components so contrast can be checked in tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl From<Rgb> for Color {
    fn from(value: Rgb) -> Self {
        Self::Rgb(value.0, value.1, value.2)
    }
}

impl Rgb {
    /// Parses only # plus six ASCII hex digits, without aliases or trimming.
    #[must_use]
    pub fn from_hex(value: &str) -> Option<Self> {
        let bytes = value.as_bytes();
        if bytes.len() != 7 || bytes[0] != b'#' || !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        Some(Self(
            u8::from_str_radix(&value[1..3], 16).ok()?,
            u8::from_str_radix(&value[3..5], 16).ok()?,
            u8::from_str_radix(&value[5..7], 16).ok()?,
        ))
    }
    /// Canonical serialization of a typed RGB value.
    #[must_use]
    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }

    /// WCAG relative luminance.
    #[must_use]
    pub fn luminance(self) -> f64 {
        fn channel(value: u8) -> f64 {
            let v = f64::from(value) / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// WCAG contrast ratio against another colour, from 1.0 to 21.0.
    #[must_use]
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        let (light, dark) = if a > b { (a, b) } else { (b, a) };
        (light + 0.05) / (dark + 0.05)
    }

    /// The colour `amount` of the way from this one to `other`, per channel,
    /// rounded to the nearest value. `amount` is clamped to `0.0..=1.0`.
    #[must_use]
    pub fn mix(self, other: Self, amount: f32) -> Self {
        let amount = mix_amount(amount);
        let channel = |from: u8, to: u8| -> u8 {
            let from = f32::from(from);
            let value = from + (f32::from(to) - from) * amount;
            value.round().clamp(0.0, 255.0) as u8
        };
        Self(
            channel(self.0, other.0),
            channel(self.1, other.1),
            channel(self.2, other.2),
        )
    }
}

/// Clamps a mix amount. A value that is not a number is treated as the final
/// colour, because the settled state is always a safe thing to show.
fn mix_amount(amount: f32) -> f32 {
    if amount.is_nan() {
        1.0
    } else {
        amount.clamp(0.0, 1.0)
    }
}

/// A resolved theme: a palette plus whether colour may be emitted at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    active: ActivePalette,
    /// When false, tokens resolve to modifiers only and no colour is emitted.
    pub color: bool,
    /// How many colours the terminal can actually show.
    pub depth: ColorDepth,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ActivePalette {
    Builtin(ThemeChoice),
    Custom(ValidatedCustomPalette),
}

/// How many colours the terminal can actually show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorDepth {
    /// 24-bit colour, emitted exactly as chosen.
    #[default]
    TrueColor,
    /// The 256-colour indexed palette, reached through the quantizer.
    Indexed256,
    /// The 16 basic ANSI colours, reached through one fixed table.
    Basic16,
    /// No colour of any kind.
    None,
}

impl ColorDepth {
    /// Whether the depth allows a painted surface, as opposed to plain cells
    /// whose background belongs to the terminal.
    #[must_use]
    pub const fn paints_surfaces(self) -> bool {
        matches!(self, Self::TrueColor | Self::Indexed256)
    }

    /// Whether a colour transition is visible at this depth.
    ///
    /// Truecolour interpolates and 256 colours step at the midpoint. At 16
    /// colours and below every transition shows its final state immediately,
    /// so none is started and the client stays asleep.
    #[must_use]
    pub const fn shows_transitions(self) -> bool {
        matches!(self, Self::TrueColor | Self::Indexed256)
    }
}

/// Where the active colour depth came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DepthSource {
    /// No override and no environment hint, so the documented fallback chose.
    #[default]
    Default,
    /// The `--color-depth` flag.
    Flag,
    /// The `ui.color-depth` configuration key.
    Configuration,
    /// The `COLORTERM` environment variable.
    Colorterm,
    /// The `TERM` environment variable.
    Term,
    /// `NO_COLOR`, `TERM=dumb`, `--plain` or colour resolved off.
    ForcedOff,
}

impl DepthSource {
    /// The exact label `doctor` reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Flag => "flag",
            Self::Configuration => "configuration",
            Self::Colorterm => "COLORTERM",
            Self::Term => "TERM",
            Self::ForcedOff => "forced off",
        }
    }
}

impl Theme {
    /// Builds a theme for a palette choice and colour availability.
    ///
    /// The depth defaults to full truecolour; the runtime narrows it with
    /// [`Theme::with_depth`] once detection has run.
    #[must_use]
    pub const fn new(choice: ThemeChoice, color: bool) -> Self {
        Self {
            active: ActivePalette::Builtin(choice),
            color,
            depth: ColorDepth::TrueColor,
        }
    }

    /// Builds a theme for a built-in palette choice at an explicit colour depth.
    #[must_use]
    pub const fn from_choice(choice: ThemeChoice, color: bool, depth: ColorDepth) -> Self {
        Self::new(choice, color).with_depth(depth)
    }

    /// Sets the colour depth this theme emits at.
    #[must_use]
    pub const fn with_depth(mut self, depth: ColorDepth) -> Self {
        self.depth = depth;
        self
    }

    /// The colour emitted for a token at the active depth, or `None` when
    /// colour must not be emitted at all.
    ///
    /// This is the single depth-aware conversion point: every style method
    /// goes through it rather than converting `Rgb` directly.
    #[must_use]
    pub fn color(&self, token: Token) -> Option<Color> {
        if !self.color || self.depth == ColorDepth::None {
            return None;
        }
        Some(self.foreground(token))
    }

    /// The colour for a token at the active depth, assuming colour is allowed.
    fn foreground(&self, token: Token) -> Color {
        match self.depth {
            // `None` is filtered by `color`, but converting as truecolour
            // keeps this total rather than panicking on an internal mistake.
            ColorDepth::TrueColor | ColorDepth::None => self.rgb(token).into(),
            ColorDepth::Indexed256 => Color::Indexed(quantize_256(self.rgb(token))),
            ColorDepth::Basic16 => basic_16(token),
        }
    }

    /// A fill for one of the painted elevation surfaces.
    ///
    /// At 16-colour depth and below this is empty, so a caller can apply it
    /// unconditionally and get the documented unpainted-surface behaviour.
    #[must_use]
    pub fn surface(&self, token: Token) -> Style {
        if self.depth.paints_surfaces()
            && let Some(colour) = self.color(token)
        {
            return Style::default().bg(colour);
        }
        Style::default()
    }

    /// The palette colour for a token, ignoring whether colour is enabled.
    #[must_use]
    pub const fn rgb(&self, token: Token) -> Rgb {
        match &self.active {
            ActivePalette::Builtin(ThemeChoice::Dark) => dark(token),
            ActivePalette::Builtin(ThemeChoice::Light) => light(token),
            ActivePalette::Builtin(ThemeChoice::HighContrast) => high_contrast(token),
            ActivePalette::Builtin(ThemeChoice::FieldIndustrial) => field_industrial(token),
            ActivePalette::Builtin(ThemeChoice::Material) => material(token),
            ActivePalette::Builtin(ThemeChoice::Atelier) => atelier(token),
            ActivePalette::Builtin(ThemeChoice::Paper) => paper(token),
            ActivePalette::Custom(palette) => palette.colors[token.index()],
        }
    }

    /// Identity derived inseparably from the active palette data.
    #[must_use]
    pub const fn selection(&self) -> ThemeSelection {
        match &self.active {
            ActivePalette::Builtin(choice) => ThemeSelection::from_builtin(*choice),
            ActivePalette::Custom(_) => ThemeSelection::Custom,
        }
    }

    /// Background colour of the interface.
    #[must_use]
    pub const fn background(&self) -> Rgb {
        self.rgb(Token::Surface)
    }

    /// The style to apply for a token.
    ///
    /// With colour disabled, emphasis is carried by modifiers so focus and
    /// selection remain visible in a monochrome terminal. At 16-colour depth
    /// the foreground comes from one table for every theme and no background is
    /// painted, so emphasis and elevation follow the colour-off rules, and a
    /// warning is bold because no yellow is readable on both black and white.
    #[must_use]
    pub fn style(&self, token: Token) -> Style {
        if !self.color || self.depth == ColorDepth::None {
            return modifier_only(token);
        }
        if self.depth == ColorDepth::Basic16 {
            return match token {
                // A filled selection background is an elevation-style paint:
                // at 16 colours selection falls back to reversed text.
                Token::Selection => modifier_only(token),
                Token::Warning | Token::TransactionActive => modifier_only(token)
                    .fg(self.foreground(token))
                    .add_modifier(Modifier::BOLD),
                _ => modifier_only(token).fg(self.foreground(token)),
            };
        }
        let style = Style::default().fg(self.foreground(token));
        match token {
            Token::Selection => Style::default()
                .bg(self.foreground(Token::Selection))
                .fg(self.foreground(Token::Surface)),
            Token::Header | Token::Focus | Token::EnvironmentProduction => {
                style.add_modifier(Modifier::BOLD)
            }
            Token::Muted => style.add_modifier(Modifier::DIM),
            Token::NullValue | Token::SyntaxComment => {
                style.add_modifier(Modifier::DIM | Modifier::ITALIC)
            }
            _ => style,
        }
    }

    /// The colours that recede the workbench behind a blocking overlay, or
    /// `None` at depths that do not paint surfaces, where nothing recedes.
    /// The layout also skips recession in ASCII mode, which the theme cannot
    /// see.
    ///
    /// Only foregrounds move: every receded glyph takes the `Border` colour,
    /// and a `Selection` fill falls back to `SurfaceAlt` so the selected row
    /// stays a quiet band instead of the brightest thing behind the overlay.
    /// No new surface tier is introduced.
    #[must_use]
    pub fn recession(&self) -> Option<Recession> {
        if !self.color || !self.depth.paints_surfaces() {
            return None;
        }
        Some(Recession {
            ink: self.foreground(Token::Border),
            selection: self.foreground(Token::Selection),
            selection_rest: self.foreground(Token::SurfaceAlt),
        })
    }

    /// A colour `amount` of the way from token `from` to token `to`, at the
    /// active depth, or `None` when colour must not be emitted.
    ///
    /// This is how a transition paints an in-between foreground without a
    /// widget ever building a colour. Truecolour interpolates. 256 colours show
    /// `from` until the midpoint and `to` from it, because a blend there would
    /// land on whichever palette entry happens to be nearest. 16 colours show
    /// `to`, the final colour, immediately. `amount` is clamped to `0.0..=1.0`.
    #[must_use]
    pub fn mix(&self, from: Token, to: Token, amount: f32) -> Option<Color> {
        if !self.color || self.depth == ColorDepth::None {
            return None;
        }
        let amount = mix_amount(amount);
        Some(match self.depth {
            ColorDepth::TrueColor => self.rgb(from).mix(self.rgb(to), amount).into(),
            ColorDepth::Indexed256 => self.foreground(if amount < 0.5 { from } else { to }),
            ColorDepth::Basic16 | ColorDepth::None => self.foreground(to),
        })
    }
}

/// How a cell behind a blocking overlay is repainted, resolved at one depth.
///
/// Built only by [`Theme::recession`], so every colour still comes from a
/// token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recession {
    /// The foreground every receded cell takes: the theme's `Border`.
    pub ink: Color,
    /// The `Selection` fill a receded cell may carry.
    pub selection: Color,
    /// What a receded `Selection` fill becomes: `SurfaceAlt`.
    pub selection_rest: Color,
}

impl Recession {
    /// Recedes one cell in place. The symbol is never touched, so the words
    /// behind the overlay read exactly as they did. `DIM` is dropped so every
    /// receded glyph sits at the same quiet tone rather than some vanishing.
    pub fn apply(&self, cell: &mut ratatui::buffer::Cell) {
        cell.fg = self.ink;
        if cell.bg == self.selection {
            cell.bg = self.selection_rest;
        }
        cell.modifier.remove(Modifier::DIM);
    }
}

/// The colour-off emphasis rules, shared by `ColorDepth::None` and `Basic16`.
fn modifier_only(token: Token) -> Style {
    match token {
        Token::Focus | Token::Header => Style::default().add_modifier(Modifier::BOLD),
        Token::Selection => Style::default().add_modifier(Modifier::REVERSED),
        Token::Danger | Token::EnvironmentProduction | Token::TransactionFailed => {
            Style::default().add_modifier(Modifier::BOLD)
        }
        Token::Muted | Token::NullValue | Token::SyntaxComment => {
            Style::default().add_modifier(Modifier::DIM)
        }
        // Keywords stay emphasised without colour. The rest of the
        // syntax tokens are plain text, because a buffer where every
        // second word is bold is harder to read, not easier.
        Token::SyntaxKeyword => Style::default().add_modifier(Modifier::BOLD),
        _ => Style::default(),
    }
}

const fn dark(token: Token) -> Rgb {
    match token {
        Token::Surface => Rgb(0x11, 0x13, 0x1d),
        Token::SurfaceAlt => Rgb(0x22, 0x26, 0x3a),
        Token::SurfacePane => Rgb(0x1b, 0x1e, 0x2e),
        Token::SurfaceOverlay => Rgb(0x29, 0x2e, 0x42),
        Token::Text => Rgb(0xe6, 0xe9, 0xef),
        Token::Muted => Rgb(0x9a, 0xa4, 0xb2),
        Token::Border => Rgb(0x41, 0x48, 0x68),
        Token::Focus => Rgb(0x82, 0xaa, 0xff),
        Token::Success => Rgb(0x77, 0xd4, 0xa3),
        Token::Warning => Rgb(0xe6, 0xb4, 0x50),
        Token::Danger | Token::TransactionFailed => Rgb(0xff, 0x8f, 0x8f),
        Token::Info => Rgb(0x8a, 0xd5, 0xf0),
        Token::EnvironmentProduction => Rgb(0xff, 0x9e, 0x9e),
        Token::EnvironmentNonProduction => Rgb(0x9a, 0xa4, 0xb2),
        Token::TransactionActive => Rgb(0xe6, 0xb4, 0x50),
        Token::NullValue => Rgb(0x94, 0x9c, 0xaa),
        Token::Selection => Rgb(0x9a, 0xb8, 0xe8),
        Token::Header => Rgb(0xc8, 0xd3, 0xe3),
        Token::SyntaxKeyword => Rgb(0xc9, 0x9c, 0xf0),
        Token::SyntaxLiteral => Rgb(0x9e, 0xd6, 0x7e),
        Token::SyntaxNumber => Rgb(0xf0, 0xc0, 0x74),
        Token::SyntaxComment => Rgb(0x92, 0x9c, 0xad),
        Token::SyntaxIdentifier => Rgb(0x7d, 0xcf, 0xff),
    }
}

const fn light(token: Token) -> Rgb {
    // Designed for a light terminal rather than inverted from the dark palette:
    // hues are darkened and desaturated so they stay legible on near-white.
    match token {
        Token::Surface => Rgb(0xe6, 0xe9, 0xef),
        Token::SurfaceAlt => Rgb(0xe2, 0xe6, 0xf0),
        Token::SurfacePane => Rgb(0xf4, 0xf6, 0xf9),
        Token::SurfaceOverlay => Rgb(0xdc, 0xe0, 0xe8),
        Token::Text => Rgb(0x1a, 0x1e, 0x26),
        Token::Muted => Rgb(0x55, 0x5e, 0x6b),
        Token::Border => Rgb(0xc4, 0xca, 0xd3),
        Token::Focus => Rgb(0x1e, 0x4f, 0xbd),
        Token::Success => Rgb(0x0e, 0x63, 0x3e),
        Token::Warning => Rgb(0x7a, 0x4d, 0x00),
        Token::Danger | Token::TransactionFailed => Rgb(0xa8, 0x18, 0x12),
        Token::Info => Rgb(0x0a, 0x55, 0x74),
        Token::EnvironmentProduction => Rgb(0x8f, 0x0f, 0x1a),
        Token::EnvironmentNonProduction => Rgb(0x55, 0x5e, 0x6b),
        Token::TransactionActive => Rgb(0x7a, 0x4d, 0x00),
        Token::NullValue => Rgb(0x5a, 0x64, 0x72),
        Token::Selection => Rgb(0x33, 0x5b, 0xa8),
        Token::Header => Rgb(0x2b, 0x32, 0x3d),
        Token::SyntaxKeyword => Rgb(0x6b, 0x21, 0xa8),
        Token::SyntaxLiteral => Rgb(0x0e, 0x63, 0x3e),
        Token::SyntaxNumber => Rgb(0x7a, 0x4d, 0x00),
        Token::SyntaxComment => Rgb(0x5b, 0x64, 0x71),
        Token::SyntaxIdentifier => Rgb(0x0a, 0x55, 0x74),
    }
}

const fn high_contrast(token: Token) -> Rgb {
    match token {
        Token::Surface | Token::SurfaceAlt | Token::SurfacePane => Rgb(0x00, 0x00, 0x00),
        Token::SurfaceOverlay => Rgb(0x10, 0x10, 0x10),
        Token::Text | Token::Border | Token::Header => Rgb(0xff, 0xff, 0xff),
        Token::Muted | Token::NullValue | Token::EnvironmentNonProduction => Rgb(0xd0, 0xd0, 0xd0),
        Token::Focus | Token::Warning | Token::TransactionActive => Rgb(0xff, 0xff, 0x00),
        Token::Success => Rgb(0x5c, 0xff, 0xa8),
        Token::Danger | Token::TransactionFailed | Token::EnvironmentProduction => {
            Rgb(0xff, 0x8c, 0x8c)
        }
        Token::Info => Rgb(0x7d, 0xf0, 0xff),
        Token::Selection => Rgb(0xff, 0xff, 0xff),
        Token::SyntaxKeyword => Rgb(0xb5, 0xd0, 0xff),
        Token::SyntaxLiteral => Rgb(0x5c, 0xff, 0xa8),
        Token::SyntaxNumber => Rgb(0xff, 0xff, 0x00),
        Token::SyntaxComment => Rgb(0xd0, 0xd0, 0xd0),
        Token::SyntaxIdentifier => Rgb(0x7d, 0xf0, 0xff),
    }
}

const fn field_industrial(token: Token) -> Rgb {
    // Matte anodized charcoal/slate surfaces with Dieter Rams / Teenage
    // Engineering signal orange, phosphor amber, alpine sage, and warm bone.
    match token {
        Token::Surface => Rgb(0x16, 0x18, 0x1e),
        Token::SurfacePane => Rgb(0x1c, 0x1f, 0x27),
        Token::SurfaceAlt => Rgb(0x23, 0x27, 0x32),
        Token::SurfaceOverlay => Rgb(0x2a, 0x2f, 0x3d),
        Token::Text => Rgb(0xf4, 0xf3, 0xef),
        Token::Muted | Token::EnvironmentNonProduction => Rgb(0x9b, 0xa3, 0xb4),
        Token::Border => Rgb(0x3e, 0x46, 0x5b),
        Token::Focus => Rgb(0xff, 0x6a, 0x00),
        Token::Success => Rgb(0x24, 0xc9, 0x92),
        Token::Warning | Token::TransactionActive | Token::SyntaxNumber => Rgb(0xfb, 0xbf, 0x24),
        Token::Danger | Token::TransactionFailed => Rgb(0xff, 0x75, 0x75),
        Token::Info => Rgb(0x72, 0xc9, 0xee),
        Token::EnvironmentProduction => Rgb(0xff, 0x82, 0x82),
        Token::NullValue => Rgb(0x94, 0x9c, 0xae),
        Token::Selection => Rgb(0x9a, 0xb8, 0xe8),
        Token::Header => Rgb(0xfa, 0xf8, 0xf2),
        Token::SyntaxKeyword => Rgb(0xff, 0x92, 0x48),
        Token::SyntaxLiteral => Rgb(0x7a, 0xd9, 0xa8),
        Token::SyntaxComment => Rgb(0x90, 0x99, 0xab),
        Token::SyntaxIdentifier => Rgb(0x7a, 0xcd, 0xf0),
    }
}

const fn material(token: Token) -> Rgb {
    // Google Material Design 3 tonal dark surfaces with cool slate typography
    // and blue, cyan, sage, amber, and coral accents.
    match token {
        Token::Surface => Rgb(0x11, 0x13, 0x18),
        Token::SurfacePane => Rgb(0x19, 0x1c, 0x22),
        Token::SurfaceAlt => Rgb(0x22, 0x26, 0x2e),
        Token::SurfaceOverlay => Rgb(0x2b, 0x30, 0x3a),
        Token::Text => Rgb(0xe3, 0xe8, 0xf0),
        Token::Header => Rgb(0xf1, 0xf5, 0xfb),
        Token::Muted | Token::EnvironmentNonProduction | Token::NullValue => Rgb(0x9a, 0xa3, 0xb2),
        Token::Border => Rgb(0x3d, 0x44, 0x52),
        Token::Focus | Token::Selection => Rgb(0x8a, 0xb4, 0xf8),
        Token::Success | Token::SyntaxLiteral => Rgb(0x81, 0xc9, 0x95),
        Token::Warning | Token::TransactionActive | Token::SyntaxNumber => Rgb(0xfd, 0xd6, 0x63),
        Token::Danger | Token::TransactionFailed | Token::EnvironmentProduction => {
            Rgb(0xf2, 0x8b, 0x82)
        }
        Token::Info | Token::SyntaxIdentifier => Rgb(0x78, 0xd9, 0xec),
        Token::SyntaxKeyword => Rgb(0xc5, 0x8a, 0xf9),
        Token::SyntaxComment => Rgb(0x93, 0x9c, 0xa9),
    }
}

const fn atelier(token: Token) -> Rgb {
    // Warm obsidian-espresso editorial surfaces with Anthropic terracotta, champagne, and eucalyptus ink.
    match token {
        Token::Surface => Rgb(0x14, 0x12, 0x10),
        Token::SurfacePane => Rgb(0x1b, 0x19, 0x17),
        Token::SurfaceAlt => Rgb(0x24, 0x21, 0x1e),
        Token::SurfaceOverlay => Rgb(0x2e, 0x2a, 0x26),
        Token::Text => Rgb(0xf2, 0xec, 0xe1),
        Token::Header => Rgb(0xfa, 0xf5, 0xec),
        Token::Muted | Token::EnvironmentNonProduction => Rgb(0xad, 0xa3, 0x96),
        Token::NullValue => Rgb(0xa6, 0x9c, 0x8f),
        Token::Border => Rgb(0x4a, 0x43, 0x3c),
        Token::Focus => Rgb(0xe6, 0x82, 0x5c),
        Token::Selection => Rgb(0xd8, 0xbe, 0x9a),
        Token::Success => Rgb(0x84, 0xc5, 0x9f),
        Token::Warning | Token::TransactionActive => Rgb(0xe6, 0xbd, 0x6a),
        Token::Danger | Token::TransactionFailed => Rgb(0xeb, 0x84, 0x7d),
        Token::EnvironmentProduction => Rgb(0xee, 0x88, 0x7e),
        Token::Info => Rgb(0x8e, 0xc5, 0xbc),
        Token::SyntaxKeyword => Rgb(0xd9, 0xa3, 0xd2),
        Token::SyntaxLiteral => Rgb(0x96, 0xc9, 0x8d),
        Token::SyntaxNumber => Rgb(0xe9, 0xbf, 0x70),
        Token::SyntaxComment => Rgb(0xa6, 0x9d, 0x90),
        Token::SyntaxIdentifier => Rgb(0x9a, 0xc6, 0xc2),
    }
}

const fn paper(token: Token) -> Rgb {
    // Warm Anthropic archival rag-paper light surfaces with rich Sienna, Prussian, and forest ink.
    match token {
        Token::Surface => Rgb(0xea, 0xe3, 0xd5),
        Token::SurfacePane => Rgb(0xf6, 0xf1, 0xe7),
        Token::SurfaceAlt => Rgb(0xe4, 0xdc, 0xcd),
        Token::SurfaceOverlay => Rgb(0xdb, 0xd2, 0xc1),
        Token::Text => Rgb(0x1e, 0x1b, 0x18),
        Token::Header => Rgb(0x14, 0x11, 0x0f),
        Token::Muted | Token::EnvironmentNonProduction => Rgb(0x4b, 0x44, 0x3c),
        Token::NullValue => Rgb(0x4f, 0x48, 0x40),
        Token::Border => Rgb(0xb8, 0xae, 0x9e),
        Token::Focus => Rgb(0x9a, 0x31, 0x15),
        Token::Selection => Rgb(0x25, 0x48, 0x6b),
        Token::Success => Rgb(0x18, 0x59, 0x3b),
        Token::Warning | Token::TransactionActive | Token::SyntaxNumber => Rgb(0x71, 0x43, 0x04),
        Token::Danger | Token::TransactionFailed => Rgb(0x96, 0x1b, 0x21),
        Token::EnvironmentProduction => Rgb(0x8b, 0x16, 0x1e),
        Token::Info | Token::SyntaxIdentifier => Rgb(0x14, 0x4f, 0x63),
        Token::SyntaxKeyword => Rgb(0x66, 0x27, 0x5f),
        Token::SyntaxLiteral => Rgb(0x19, 0x57, 0x37),
        Token::SyntaxComment => Rgb(0x4e, 0x47, 0x3f),
    }
}

impl Theme {
    /// A filled capsule: the token as a background, the surface as the text.
    ///
    /// Used for the markers that must be impossible to miss, such as the
    /// environment classification. When the token's contrast against `Surface`
    /// is below the active theme's text threshold (for example on a custom
    /// theme whose status token was admitted at 3.0:1), falls back to the
    /// foreground-on-surface bold badge style.
    #[must_use]
    pub fn capsule(&self, token: Token) -> Style {
        if !self.color || self.depth == ColorDepth::None {
            return Style::default().add_modifier(Modifier::REVERSED);
        }
        if !self.depth.paints_surfaces() {
            return Style::default().add_modifier(Modifier::REVERSED);
        }
        let threshold = match self.selection() {
            ThemeSelection::HighContrast => 7.0,
            _ => 4.5,
        };
        if self.rgb(token).contrast(self.rgb(Token::Surface)) < threshold {
            return self.style(token).add_modifier(Modifier::BOLD);
        }
        match self.color(token) {
            Some(fill) => Style::default()
                .bg(fill)
                .fg(self.foreground(Token::Surface))
                .add_modifier(Modifier::BOLD),
            None => Style::default().add_modifier(Modifier::REVERSED),
        }
    }

    /// Whether a stripe can be told from the pane it lies on, in the colours that
    /// are drawn. At 256 colours two tones of a theme can become one.
    #[must_use]
    pub fn has_visible_stripe(&self) -> bool {
        self.surface(Token::SurfaceAlt).bg != self.surface(Token::SurfacePane).bg
    }

    /// The background of an alternating result row.
    ///
    /// Striping is a reading aid across wide rows. With colour off it is absent
    /// rather than faked, because a modifier applied to every second row would
    /// be noise rather than help. At 16-colour depth it is absent for the same
    /// reason as the elevation surfaces.
    #[must_use]
    pub fn stripe(&self) -> Style {
        self.surface(Token::SurfaceAlt)
    }

    /// Text drawn on a striped row.
    #[must_use]
    pub fn on_stripe(&self, token: Token) -> Style {
        let mut style = self.style(token);
        if let Some(background) = self.surface(Token::SurfaceAlt).bg {
            style = style.bg(background);
        }
        style
    }

    /// A subtle surface-backed badge: `SurfaceAlt` background (at depths that
    /// paint surfaces) with bold `token` foreground.
    #[must_use]
    pub fn pill(&self, token: Token) -> Style {
        self.surface_badge(token, Token::SurfaceAlt, false)
    }

    /// An elevated keycap badge for chrome rails: `SurfaceOverlay` background
    /// (at depths that paint surfaces) with bold `token` foreground.
    #[must_use]
    pub fn keycap(&self, token: Token) -> Style {
        self.surface_badge(token, Token::SurfaceOverlay, false)
    }

    /// A recessed badge for `SurfaceOverlay` modals: `SurfaceAlt` background
    /// (at depths that paint surfaces) with bold, non-dimmed `token` foreground.
    #[must_use]
    pub fn recessed_pill(&self, token: Token) -> Style {
        self.surface_badge(token, Token::SurfaceAlt, true)
    }

    /// The selected tab in a modal tab strip.
    ///
    /// Where surfaces are painted it is a recessed pill in `token`, so the
    /// strip reads as metadata rather than as a safety marker. At 16 colours
    /// and without colour a recessed pill has no fill, and a bold word alone
    /// is too easy to miss, so the tab is reversed instead: which tab is
    /// selected must survive the loss of colour.
    #[must_use]
    pub fn active_tab(&self, token: Token) -> Style {
        if self.color && self.depth.paints_surfaces() {
            self.recessed_pill(token)
        } else {
            self.style(token)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED)
        }
    }

    fn surface_badge(&self, token: Token, surface_token: Token, strip_dim: bool) -> Style {
        let mut style = self.style(token);
        if strip_dim {
            style.add_modifier.remove(Modifier::DIM | Modifier::ITALIC);
        }
        if self.color && self.depth != ColorDepth::None {
            style = style.add_modifier(Modifier::BOLD);
        }
        if let Some(bg) = self.surface(surface_token).bg {
            style = style.bg(bg);
        }
        style
    }

    /// Gradient endpoints for the identity mark banner.
    #[must_use]
    pub const fn banner_anchors(&self) -> (Rgb, Rgb) {
        match &self.active {
            ActivePalette::Builtin(ThemeChoice::Dark) => {
                (Rgb(0xFF, 0x6A, 0x00), Rgb(0xFB, 0xBF, 0x24))
            }
            ActivePalette::Builtin(ThemeChoice::Light) => {
                (Rgb(0x1C, 0x1E, 0x26), Rgb(0x9E, 0x32, 0x00))
            }
            ActivePalette::Builtin(ThemeChoice::HighContrast) => {
                (Rgb(0xB5, 0xD0, 0xFF), Rgb(0x7D, 0xF0, 0xFF))
            }
            ActivePalette::Builtin(ThemeChoice::FieldIndustrial) => {
                (Rgb(0xFF, 0x6A, 0x00), Rgb(0xFB, 0xBF, 0x24))
            }
            ActivePalette::Builtin(ThemeChoice::Material) => {
                (Rgb(0x8A, 0xB4, 0xF8), Rgb(0x78, 0xD9, 0xEC))
            }
            ActivePalette::Builtin(ThemeChoice::Atelier) => {
                (Rgb(0xE6, 0x82, 0x5C), Rgb(0xE6, 0xBD, 0x6A))
            }
            ActivePalette::Builtin(ThemeChoice::Paper) => {
                (Rgb(0x9A, 0x31, 0x15), Rgb(0x25, 0x48, 0x6B))
            }
            ActivePalette::Custom(_) => (self.rgb(Token::SyntaxKeyword), self.rgb(Token::Info)),
        }
    }

    /// Interpolates linearly between the banner gradient anchors for a given column.
    #[must_use]
    pub fn banner_column_rgb(&self, col: usize, width: usize) -> Rgb {
        let (a, b) = self.banner_anchors();
        if width <= 1 {
            return a;
        }
        let span = (width - 1) as i32;
        let c = (col as i32).min(span);
        let lerp = |ca: u8, cb: u8| -> u8 {
            let val = (i32::from(ca) * (span - c) + i32::from(cb) * c + span / 2) / span;
            val.clamp(0, 255) as u8
        };
        Rgb(lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2))
    }

    /// Resolves the depth-aware style for a banner column.
    #[must_use]
    pub fn banner_column_style(&self, col: usize, width: usize) -> Style {
        if !self.color || matches!(self.depth, ColorDepth::None) {
            return Style::default();
        }
        match self.depth {
            ColorDepth::TrueColor => Style::default().fg(self.banner_column_rgb(col, width).into()),
            ColorDepth::Indexed256 => Style::default().fg(Color::Indexed(quantize_256(
                self.banner_column_rgb(col, width),
            ))),
            ColorDepth::Basic16 => {
                let token = if col < width / 2 {
                    Token::Focus
                } else {
                    Token::Info
                };
                Style::default().fg(basic_16(token))
            }
            ColorDepth::None => Style::default(),
        }
    }

    /// Precomputes the per-column style ramp of length `width` used by every row.
    #[must_use]
    pub fn banner_ramp(&self, width: usize) -> Vec<Style> {
        (0..width)
            .map(|col| self.banner_column_style(col, width))
            .collect()
    }
}

/// The foreground for a token at 16 colours, the same in every theme.
///
/// No surface is painted at this depth, and the terminal does not say whether
/// its background is black or white. So ordinary text takes the terminal's own
/// default foreground, which its owner can read by definition, and only two
/// inks are used beside it: bright red and bright blue. With xterm's palette
/// each reaches about 4:1 against black and against white. White, grey, green,
/// yellow and cyan are not used, because each of them disappears on one of the
/// two, and neither is dark blue. A token without an ink of its own is told
/// apart by its modifiers and its words.
const fn basic_16(token: Token) -> Color {
    match token {
        Token::Danger | Token::EnvironmentProduction | Token::TransactionFailed => {
            Color::Indexed(9)
        }
        Token::Focus | Token::Selection | Token::SyntaxKeyword => Color::Indexed(12),
        Token::Text
        | Token::Header
        | Token::Border
        | Token::Muted
        | Token::Success
        | Token::Warning
        | Token::Info
        | Token::EnvironmentNonProduction
        | Token::TransactionActive
        | Token::NullValue
        | Token::SyntaxLiteral
        | Token::SyntaxNumber
        | Token::SyntaxComment
        | Token::SyntaxIdentifier
        | Token::Surface
        | Token::SurfaceAlt
        | Token::SurfacePane
        | Token::SurfaceOverlay => Color::Reset,
    }
}

/// Maps a truecolour to the nearest xterm-256 index.
///
/// Candidates are the 6x6x6 colour cube (indices 16-231, component levels
/// `[0, 95, 135, 175, 215, 255]`) and the grey ramp (indices 232-255, values
/// `8, 18, .. 238`). The result is the candidate with the smallest squared RGB
/// distance; ties resolve to the lower index. Indices 0-15 are never produced
/// because they are terminal-redefinable and unpredictable.
#[must_use]
pub const fn quantize_256(rgb: Rgb) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

    // Squared RGB distance is separable across channels, so the nearest cube
    // point minimizes each channel independently with ties resolved downward.
    let r = cube_channel(rgb.0);
    let g = cube_channel(rgb.1);
    let b = cube_channel(rgb.2);
    let cube_index = 16 + r * 36 + g * 6 + b;
    let cube_distance = distance_squared(
        rgb,
        Rgb(LEVELS[r as usize], LEVELS[g as usize], LEVELS[b as usize]),
    );

    // Along the grey diagonal (v, v, v), squared distance to (r, g, b) is a
    // symmetric parabola centered at (r + g + b) / 3. For v(s) = 8 + 10*s,
    // step s beats or ties s + 1 iff r + g + b <= 39 + 30*s.
    let sum = rgb.0 as u16 + rgb.1 as u16 + rgb.2 as u16;
    let grey_step = match sum.saturating_sub(10) / 30 {
        step if step < 23 => step as u8,
        _ => 23,
    };
    let grey_value = 8 + 10 * grey_step;
    let grey_distance = distance_squared(rgb, Rgb(grey_value, grey_value, grey_value));

    if grey_distance < cube_distance {
        232 + grey_step
    } else {
        cube_index
    }
}

/// Nearest 6-level xterm cube index for one channel, breaking exact ties downward.
const fn cube_channel(value: u8) -> u8 {
    if value <= 47 {
        0
    } else if value <= 115 {
        1
    } else if value <= 155 {
        2
    } else if value <= 195 {
        3
    } else if value <= 235 {
        4
    } else {
        5
    }
}

/// Squared Euclidean distance between two RGB colours.
const fn distance_squared(a: Rgb, b: Rgb) -> u32 {
    let dr = a.0 as i32 - b.0 as i32;
    let dg = a.1 as i32 - b.1 as i32;
    let db = a.2 as i32 - b.2 as i32;
    (dr * dr + dg * dg + db * db) as u32
}

#[cfg(test)]
mod tests;
