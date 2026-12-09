//! A line of keys of the catalogs, as `[↑] [↓] navigate  [OK] select`:
//! each key between brackets, then what the keys before it do. The apps
//! draw each key as a key cap, so the catalogs say which words are keys
//! and the spaces between two commands are the apps' to draw.

/// One command of a line of keys: its keys, then what they do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    pub keys: Vec<String>,
    pub action: String,
}

/// The commands of `line`, in order. Text before the first key is a
/// command without keys.
pub fn commands(line: &str) -> Vec<Command> {
    let mut commands: Vec<Command> = Vec::new();
    let mut rest = line;
    loop {
        let (text, key) = match rest.split_once('[') {
            Some((text, after)) => (text, Some(after)),
            None => (rest, None),
        };
        add_action(&mut commands, text.trim());
        let Some(after) = key else { return commands };
        let (key, next) = after.split_once(']').unwrap_or((after, ""));
        add_key(&mut commands, key.trim());
        rest = next;
    }
}

/// `text`, unless empty, as what the last command's keys do, if they do
/// nothing yet, else as a command without keys.
fn add_action(commands: &mut Vec<Command>, text: &str) {
    if text.is_empty() {
        return;
    }
    match commands.last_mut() {
        Some(command) if command.action.is_empty() => command.action = text.into(),
        _ => commands.push(Command { keys: Vec::new(), action: text.into() }),
    }
}

/// `key` as one more key of the last command, if it does nothing yet,
/// else as the first key of a new command.
fn add_key(commands: &mut Vec<Command>, key: &str) {
    match commands.last_mut() {
        Some(command) if command.action.is_empty() => command.keys.push(key.into()),
        _ => commands.push(Command { keys: vec![key.into()], action: String::new() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(keys: &[&str], action: &str) -> Command {
        Command { keys: keys.iter().map(|key| key.to_string()).collect(), action: action.into() }
    }

    #[test]
    fn each_command_takes_the_keys_before_its_action() {
        assert_eq!(
            commands("[↑] [↓] navigate  [Page ↑] [Page ↓] page  [Esc] close"),
            [command(&["↑", "↓"], "navigate"), command(&["Page ↑", "Page ↓"], "page"), command(&["Esc"], "close")],
        );
    }

    #[test]
    fn text_without_keys_is_one_command() {
        assert_eq!(commands("Type to search"), [command(&[], "Type to search")]);
        assert_eq!(commands("Type  [Esc] close"), [command(&[], "Type"), command(&["Esc"], "close")]);
    }

    #[test]
    fn keys_at_the_end_make_a_command_without_action() {
        assert_eq!(commands("[OK] select [Back]"), [command(&["OK"], "select"), command(&["Back"], "")]);
        assert_eq!(commands("[OK"), [command(&["OK"], "")]);
    }

    #[test]
    fn every_line_of_keys_of_the_catalogs_gives_each_command_keys_and_an_action() {
        for language in crate::language::Language::ALL {
            for line in language.source().lines().filter_map(|line| line.split_once(" = ")).map(|(_, value)| value) {
                if !line.starts_with('[') {
                    continue;
                }
                for command in commands(line) {
                    assert!(!command.keys.is_empty() && !command.action.is_empty(), "{language}: {line}");
                    assert!(command.keys.iter().chain([&command.action]).all(|part| !part.contains(['[', ']'])), "{language}: {line}");
                }
            }
        }
    }
}
