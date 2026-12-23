//! The `client_chat_clear` hook: a declaration the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// Asked before the game clears the chat HUD (`ChatComponent.clearMessages`):
    /// entering a world or server, the server's chat reset, the clear chat key
    /// (F3+D) and one replay opening over another. Set `cancel` to keep the
    /// chat as it is, the sent history included; on a new world or server the
    /// kept lines lose their command, dialog and custom clicks. `clear_sent` is vanilla's
    /// argument: whether the list of sent messages goes too. One world entry
    /// may ask more than once. A mod's own `host.clear_chat` does not ask.
    #[hook(side = "client", contract = "cancel", out = "cancel")]
    fn client_chat_clear(clear_sent: bool, cancel: &mut bool);
}
