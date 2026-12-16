use std::collections::BTreeMap;
use std::fmt;

use bower_shared::{BowerError, ErrorKind, PlatformKey};

use crate::CommandId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// The modifier set of one chord.
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub sup: bool,
}

impl Mods {
    /// True when all modifier flags are false.
    pub fn is_empty(self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.sup
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// One key with its modifiers.
pub struct Chord {
    pub mods: Mods,
    pub key: PlatformKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The reason that a chord or a sequence does not parse.
pub struct ChordError(pub String);

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChordError {}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mods.ctrl {
            f.write_str("C-")?;
        }
        if self.mods.shift {
            f.write_str("S-")?;
        }
        if self.mods.alt {
            f.write_str("A-")?;
        }
        if self.mods.sup {
            f.write_str("D-")?;
        }
        write!(f, "{}", self.key)
    }
}

impl Chord {
    /// Read one token, for example `C-w`, `Ctrl+w`, `S-F5`, or `Space`.
    pub fn parse(token: &str) -> Result<Self, ChordError> {
        if token.is_empty() {
            return Err(ChordError("an empty chord".into()));
        }
        // The keymap accepts `Ctrl+w` and `C-w` for one chord (D-19).
        let joined;
        let token = if token.contains('+') && token != "+" {
            joined = token.replace('+', "-");
            joined.as_str()
        } else {
            token
        };
        let parts: Vec<&str> = token.split('-').collect();
        if parts.len() == 1 {
            let key = PlatformKey::parse(token).map_err(|error| ChordError(error.0))?;
            let (mods, key) = canonical_letter(Mods::default(), key);
            return Ok(Self { mods, key });
        }
        let (mods, key) = parts.split_at(parts.len() - 1);
        let mut set = Mods::default();
        for part in mods {
            match part.to_ascii_lowercase().as_str() {
                "c" | "ctrl" | "control" => set.ctrl = true,
                "s" | "shift" => set.shift = true,
                "a" | "alt" | "m" | "meta" => set.alt = true,
                "d" | "super" | "cmd" | "win" => set.sup = true,
                other => return Err(ChordError(format!("unknown modifier {other:?}"))),
            }
        }
        let key = PlatformKey::parse(key[0]).map_err(|error| ChordError(error.0))?;
        let (mods, key) = canonical_letter(set, key);
        Ok(Self { mods, key })
    }
}

/// Canonicalize a letter chord (design section 3.7).
///
/// The window turns a shifted letter into an upper-case key with no shift
/// flag. An upper-case letter key therefore carries the shift (D-51).
fn canonical_letter(mut mods: Mods, key: PlatformKey) -> (Mods, PlatformKey) {
    let text = key.as_str();
    let letter = text.len() == 1
        && text
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic());
    if !letter {
        return (mods, key);
    }
    if mods.shift || text.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        mods.shift = false;
        let upper = text.to_ascii_uppercase();
        let key = PlatformKey::parse(&upper).unwrap_or(key);
        return (mods, key);
    }
    (mods, key)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// One chord sequence, for example `C-w v` or `gg`.
pub struct Sequence(pub Box<[Chord]>);

impl Sequence {
    /// The chords of the sequence.
    pub fn chords(&self) -> &[Chord] {
        &self.0
    }

    /// True when the sequence holds no chord.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Sequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for chord in self.0.iter() {
            if !first {
                f.write_str(" ")?;
            }
            write!(f, "{chord}")?;
            first = false;
        }
        Ok(())
    }
}

/// Read one chord string.
///
/// A whitespace group holds either one chord or one plain key run, so `gg`
/// reads as two chords and `Space` reads as one (design section 3.6).
pub fn parse_sequence(text: &str) -> Result<Sequence, ChordError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ChordError("an empty sequence".into()));
    }
    let mut chords = Vec::new();
    for token in text.split_whitespace() {
        if PlatformKey::parse(token).is_ok() || token.contains('-') || token.contains('+') {
            chords.push(Chord::parse(token)?);
        } else {
            for piece in token.chars() {
                chords.push(Chord::parse(&piece.to_string())?);
            }
        }
    }
    Ok(Sequence(chords.into_boxed_slice()))
}

/// Replace each `<leader>` with the leader chords (R-76, D-23).
pub fn expand_leader(text: &str, leader: &str) -> String {
    if !text.contains("<leader>") {
        return text.to_string();
    }
    let leader = leader.trim();
    let replacement = if leader.is_empty() {
        String::new()
    } else {
        format!("{leader} ")
    };
    text.replace("<leader>", &replacement).trim().to_string()
}

/// One node of the chord trie.
#[derive(Debug, Default)]
struct Node {
    command: Option<CommandId>,
    children: BTreeMap<Chord, Node>,
}

#[derive(Debug, Default)]
/// A trie from a chord sequence to a command id (design section 9).
pub struct Trie {
    root: Node,
}

impl Trie {
    /// An empty trie.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one sequence. A duplicate sequence returns an error.
    pub fn insert(&mut self, sequence: &Sequence, id: CommandId) -> Result<(), BowerError> {
        if sequence.is_empty() {
            return Err(BowerError::new(ErrorKind::Parse, "an empty chord sequence"));
        }
        let mut node = &mut self.root;
        for chord in sequence.chords() {
            node = node.children.entry(chord.clone()).or_default();
        }
        if let Some(held) = node.command {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                format!("{sequence} already calls {}", held.as_str()),
            ));
        }
        node.command = Some(id);
        Ok(())
    }

    /// The command at an exact sequence. A prefix returns `None`.
    pub fn lookup(&self, sequence: &Sequence) -> Option<CommandId> {
        let mut node = &self.root;
        for chord in sequence.chords() {
            node = node.children.get(chord)?;
        }
        node.command
    }

    /// True when the sequence is a prefix of a longer binding.
    pub fn is_prefix(&self, sequence: &Sequence) -> bool {
        let mut node = &self.root;
        for chord in sequence.chords() {
            match node.children.get(chord) {
                Some(next) => node = next,
                None => return false,
            }
        }
        !node.children.is_empty()
    }

    /// The next chords below one prefix, with the command of each.
    pub fn children(&self, prefix: &[Chord]) -> Vec<(Chord, Option<CommandId>)> {
        let mut node = &self.root;
        for chord in prefix {
            match node.children.get(chord) {
                Some(next) => node = next,
                None => return Vec::new(),
            }
        }
        node.children
            .iter()
            .map(|(chord, child)| (chord.clone(), child.command))
            .collect()
    }

    /// The first sequence that calls one command, in stable chord order.
    ///
    /// The walk reads the root first, then the children in chord order.
    pub fn first_sequence(&self, id: CommandId) -> Option<Sequence> {
        fn walk(node: &Node, id: CommandId, prefix: &mut Vec<Chord>) -> Option<Sequence> {
            if node.command == Some(id) {
                return Some(Sequence(prefix.clone().into_boxed_slice()));
            }
            for (chord, child) in &node.children {
                prefix.push(chord.clone());
                if let Some(found) = walk(child, id, prefix) {
                    return Some(found);
                }
                prefix.pop();
            }
            None
        }
        walk(&self.root, id, &mut Vec::new())
    }

    /// The number of command rows.
    pub fn len(&self) -> usize {
        fn count(node: &Node) -> usize {
            node.children.values().map(count).sum::<usize>() + usize::from(node.command.is_some())
        }
        count(&self.root)
    }

    /// True when the trie holds no command.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modifier_and_a_plain_run_parse() {
        let sequence = parse_sequence("C-w v").unwrap();
        assert_eq!(sequence.chords().len(), 2);
        assert!(sequence.chords()[0].mods.ctrl);
        assert_eq!(sequence.chords()[0].key.as_str(), "w");

        let run = parse_sequence("gg").unwrap();
        assert_eq!(run.chords().len(), 2);
        assert_eq!(run.chords()[1].key.as_str(), "g");

        let named = parse_sequence("Space").unwrap();
        assert_eq!(named.chords().len(), 1);
        assert_eq!(named.chords()[0].key.as_str(), "Space");
    }

    #[test]
    fn a_chord_prints_its_canonical_form() {
        assert_eq!(parse_sequence("Ctrl+w").unwrap().to_string(), "C-w");
        assert_eq!(parse_sequence("shift-F5").unwrap().to_string(), "S-F5");
        assert!(parse_sequence("C-").is_err());
        assert!(parse_sequence("X-a").is_err());
        assert!(parse_sequence("").is_err());
    }

    #[test]
    fn the_leader_expands_before_the_parse() {
        let text = expand_leader("<leader>f", "\\");
        assert_eq!(text, "\\ f");
        let sequence = parse_sequence(&text).unwrap();
        assert_eq!(sequence.chords().len(), 2);
        assert_eq!(sequence.chords()[0].key.as_str(), "\\");

        let compound = expand_leader("<leader>f", "C-a");
        assert_eq!(compound, "C-a f");
        assert_eq!(parse_sequence(&compound).unwrap().chords().len(), 2);
        assert_eq!(expand_leader("<leader>f", ""), "f");
    }

    #[test]
    fn the_trie_holds_a_prefix_and_a_leaf() {
        let mut trie = Trie::new();
        let g = parse_sequence("g").unwrap();
        let gg = parse_sequence("gg").unwrap();
        trie.insert(&g, CommandId("cursor:top")).unwrap();
        trie.insert(&gg, CommandId("cursor:bottom")).unwrap();
        assert_eq!(trie.lookup(&g).unwrap().as_str(), "cursor:top");
        assert_eq!(trie.lookup(&gg).unwrap().as_str(), "cursor:bottom");
        assert!(trie.is_prefix(&g));
        assert_eq!(trie.children(g.chords()).len(), 1);
        assert_eq!(trie.len(), 2);
        assert!(trie.lookup(&parse_sequence("x").unwrap()).is_none());
    }

    #[test]
    fn the_first_sequence_follows_the_trie_order() {
        let mut trie = Trie::new();
        let id = CommandId("cursor:top");
        trie.insert(&parse_sequence("g g").unwrap(), id).unwrap();
        trie.insert(&parse_sequence("b").unwrap(), id).unwrap();
        trie.insert(&parse_sequence("x").unwrap(), CommandId("cursor:bottom"))
            .unwrap();
        assert_eq!(
            trie.first_sequence(id).map(|sequence| sequence.to_string()),
            Some("b".into())
        );
        assert!(trie.first_sequence(CommandId("no:such")).is_none());
    }

    #[test]
    fn a_second_binding_on_one_sequence_fails() {
        let mut trie = Trie::new();
        let sequence = parse_sequence("C-w v").unwrap();
        trie.insert(&sequence, CommandId("view:split-v")).unwrap();
        let error = trie
            .insert(&sequence, CommandId("view:split-h"))
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert!(error.message.contains("view:split-v"));
    }
}
