//! ¿Se puede enviar? Lo que falta para hablar con un modelo, y cómo se arregla.

use agent_chat::{KeyState, Providers, Route};

use super::view::ChatView;

/// Lo que impide enviar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    NoProvider,
    NoModel,
    /// Aún no se sabe si la clave vale.
    Wait(String),
    /// Falta la clave de este proveedor, o no vale.
    Key {
        provider: String,
        why: String,
    },
    /// Hay que entrar con la cuenta.
    SignIn {
        provider: String,
        why: String,
    },
}

impl Block {
    pub fn text(&self) -> &str {
        match self {
            Block::NoProvider => "Añade un proveedor de modelos para empezar.",
            Block::NoModel => "Elige un modelo para empezar.",
            Block::Wait(text) => text,
            Block::Key { why, .. } | Block::SignIn { why, .. } => why,
        }
    }
}

/// El modelo al que se puede enviar ahora mismo. Todo lo que gasta pasa por aquí.
pub fn check<'a>(
    view: &ChatView,
    providers: &Providers,
    route: Option<&'a Route>,
) -> Result<&'a Route, Block> {
    if providers.all().is_empty() {
        return Err(Block::NoProvider);
    }
    let route = route.ok_or(Block::NoModel)?;
    let provider = &route.provider;
    if view.usable(provider) {
        return Ok(route);
    }
    let name = &provider.name;
    if provider.signs_in() {
        let sign_in = |why| Block::SignIn { provider: provider.id.clone(), why };
        return Err(match view.key(provider) {
            None => Block::Wait(format!("Buscando tu cuenta de {name}.")),
            Some(KeyState::Checking) => {
                Block::Wait(format!("Termina de entrar en {name} en el navegador."))
            }
            Some(KeyState::Rejected(why)) => sign_in(why.clone()),
            _ => sign_in(format!("Entra con tu cuenta de {name} para usar tu plan.")),
        });
    }
    let key = |why: String| Block::Key { provider: provider.id.clone(), why };
    Err(match view.key(provider) {
        None => Block::Wait(format!("Buscando la clave de {name}.")),
        Some(KeyState::Checking) => Block::Wait(format!("Comprobando la clave de {name}.")),
        Some(KeyState::Rejected(why)) => key(why.clone()),
        _ => key(format!("Falta la clave de {name}.")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_chat::{Event, Provider};

    /// GARANTIZA que no se envía nada sin proveedor, sin modelo o sin una clave que valga, y que
    /// uno del propio equipo no la necesita.
    #[test]
    fn solo_se_envia_a_quien_puede_contestar() {
        let mut view = ChatView::default();
        let mut all = Providers::default();
        assert_eq!(check(&view, &all, None), Err(Block::NoProvider));
        let provider = Provider::anthropic();
        all.put(provider.clone());
        assert_eq!(check(&view, &all, None), Err(Block::NoModel));

        let route = provider.first().unwrap();
        let mut now = |state: Option<KeyState>| {
            if let Some(state) = state {
                view.apply(Event::Key { account: provider.account(), state });
            }
            check(&view, &all, Some(&route)).map(|_| ())
        };
        assert!(matches!(now(None), Err(Block::Wait(_))));
        assert!(matches!(now(Some(KeyState::Checking)), Err(Block::Wait(_))));
        for bad in [KeyState::Missing, KeyState::Rejected("No vale.".into())] {
            assert!(matches!(now(Some(bad)), Err(Block::Key { .. })));
        }
        assert_eq!(now(Some(KeyState::Ready { unsaved: None })), Ok(()));

        let local = Provider { url: "http://localhost:1".into(), ..Provider::anthropic() };
        assert!(check(&ChatView::default(), &all, local.first().as_ref()).is_ok());
    }
}
