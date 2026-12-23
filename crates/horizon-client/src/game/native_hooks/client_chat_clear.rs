use super::*;

/// The hook points. Each does nothing in Horizon.
impl Game<'_> {
    /// The `client_chat_clear` hook point.
    pub(in crate::game) fn native_client_chat_clear(
        &mut self,
        call: mod_api::__private::ClientChatClearCall<'_>,
    ) {
        self.fire_client_chat_clear(call);
    }
}
