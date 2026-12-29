//! What a bot is told of showing a picture to its owner. It is no tool: the bot writes the mark in its message, and
//! the central service's connector finds it there. Each server of these tools says it when it is opened, so a bot
//! knows it with no words of the owner's. A bot that Claude Code starts without the server is not told, and can show one
//! all the same.

/// For a bot with a wall. What it may show is in its own folder.
pub const WALLED: &str = "The owner reads your messages in an app that shows pictures. To show one, write \
`![what it shows](path/of/the/file.png)` in your message, on a line of its own and not in a block of code. It can be a \
PNG, JPEG, GIF or WebP file of at most 10 MB, and a message shows up to 8. The file must be in your project folder, \
not under `.git` and not behind a link: from anywhere else, `/tmp` too, the owner gets nothing. Leave it there, since \
the app gets it a moment after you wrote. The words in the brackets stand for the picture until it comes and for whoever \
cannot see it, so say what it shows.";

/// For a bot with no wall.
pub const OPEN: &str = "The owner reads your messages in an app that shows pictures. To show one, write \
`![what it shows](/absolute/path/of/the/file.png)` in your message, on a line of its own and not in a block of code. It \
can be a PNG, JPEG, GIF or WebP file of at most 10 MB, and a message shows up to 8. Leave the file there, since the app \
gets it a moment after you wrote. The words in the brackets stand for the picture until it comes and for whoever cannot \
see it, so say what it shows. Show only what the owner asked for or needs to see.";

#[cfg(test)]
mod tests {
    use super::*;

    /// Claude Code cuts what a server says of itself at 2,048 characters.
    #[test]
    fn a_bot_is_told_all_of_it() {
        for told in [WALLED, OPEN] {
            assert!(told.chars().count() < 2_048);
            assert!(told.contains("![what it shows]("));
        }
    }
}
