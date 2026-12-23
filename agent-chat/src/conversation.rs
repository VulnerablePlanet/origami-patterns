//! Lo que se ha dicho, tal como se le manda al modelo.
//!
//! Solo se AÑADE al final: los bloques de razonamiento valen únicamente detrás de lo mismo que
//! tenían delante, y la caché también. La excepción es quitar un turno rechazado entero.

use anthropic::types::beta::messages::{
    BetaContentBlock, BetaContentBlockParam, BetaMessage, BetaMessageParam, BetaToolUseBlock,
};
use mcp_server::Outcome;

#[derive(Default)]
pub(crate) struct Conversation {
    messages: Vec<BetaMessageParam>,
    /// Dónde empieza lo último que pidió el usuario.
    turn: usize,
    /// Una respuesta que pide herramientas y todavía no las tiene todas contestadas.
    open: Option<Open>,
}

struct Open {
    reply: Vec<BetaContentBlockParam>,
    calls: Vec<BetaToolUseBlock>,
    results: Vec<BetaContentBlockParam>,
}

impl Conversation {
    pub fn messages(&self) -> Vec<BetaMessageParam> {
        self.messages.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    pub fn ask(&mut self, text: &str) {
        self.turn = self.messages.len();
        self.messages.push(BetaMessageParam::user(text));
    }

    /// Quita lo último que se pidió, con todo lo que vino después.
    pub fn take_back(&mut self) {
        self.open = None;
        self.messages.truncate(self.turn);
    }

    pub fn reply(&mut self, message: BetaMessage) {
        let blocks = echo(message);
        if !blocks.is_empty() {
            self.messages.push(BetaMessageParam::assistant(blocks));
        }
    }

    /// Una respuesta que pide herramientas. No entra en la conversación hasta [`Self::settle`].
    pub fn open(&mut self, message: BetaMessage) -> Vec<BetaToolUseBlock> {
        let calls: Vec<_> = message.tool_uses().cloned().collect();
        self.open = Some(Open { reply: echo(message), calls: calls.clone(), results: Vec::new() });
        calls
    }

    pub fn result(&mut self, call: &BetaToolUseBlock, outcome: Outcome) {
        if let Some(open) = &mut self.open {
            open.results.push(result(call, outcome));
        }
    }

    /// Cierra la respuesta abierta. Lo que no llegó a ejecutarse se contesta como interrumpido:
    /// cada llamada necesita su resultado, y lo que sí se hizo tiene que constar.
    pub fn settle(&mut self) {
        let Some(mut open) = self.open.take() else { return };
        for call in open.calls.iter().skip(open.results.len()) {
            let stopped = Outcome::error(
                "the user stopped this before it finished; read the document before going on",
            );
            open.results.push(result(call, stopped));
        }
        self.messages.push(BetaMessageParam::assistant(open.reply));
        self.messages.push(BetaMessageParam::user(open.results));
    }
}

fn result(call: &BetaToolUseBlock, outcome: Outcome) -> BetaContentBlockParam {
    if outcome.is_error {
        call.error_result(outcome.text).into()
    } else {
        call.result(outcome.text).into()
    }
}

/// La respuesta, como hay que devolvérsela. La API no admite textos vacíos ni, si otro modelo tomó
/// el relevo, el razonamiento y las llamadas del que se negó.
fn echo(message: BetaMessage) -> Vec<BetaContentBlockParam> {
    let relay = message.content.iter().rposition(|b| matches!(b, BetaContentBlock::Fallback(_)));
    message
        .content
        .into_iter()
        .enumerate()
        .filter(|(i, block)| match block {
            BetaContentBlock::Text(t) => !t.text.is_empty(),
            BetaContentBlock::Fallback(_) => true,
            _ => relay.is_none_or(|relay| *i > relay),
        })
        .map(|(_, block)| block.into())
        .collect()
}
