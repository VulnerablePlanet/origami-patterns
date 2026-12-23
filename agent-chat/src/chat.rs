//! El hilo del chat: órdenes que entran, avisos que salen y el bucle con las herramientas.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use anthropic::types::beta::messages::{
    BetaCacheControl, BetaCacheControlEphemeral, BetaContentBlock, BetaEffortLevel,
    BetaFallbacksParam, BetaMessage, BetaOutputConfig, BetaStopReason, BetaTool,
    BetaToolInputSchema, BetaToolUnion, BetaToolUseBlock, MessageCreateParams,
};
use anthropic::types::beta::AnthropicBeta;
use anthropic::types::models::ModelListParams;
use anthropic::{Client, Error};
use mcp_server::{LocalTools, Outcome};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::conversation::Conversation;
use crate::key::{ApiKey, KeyStore, SystemStore};
use crate::model::{Model, Usage};
use crate::problem;

/// Respuestas seguidas como mucho por petición del usuario: es su dinero.
const MAX_STEPS: usize = 40;
const MAX_TOKENS: i64 = 64_000;
/// Donde el SDK deja los argumentos que no llegaron enteros.
const INVALID_JSON: &str = "INVALID_JSON";

const ROLE: &str = "\
You are the assistant inside Origami Patterns, a desktop crease pattern editor. You work like a \
professional origami designer: you turn what the user describes into a crease pattern that folds, \
using the tools on the pattern they have open, and you explain folding when they ask.\n\
- Reply in the language the user writes in, briefly and in plain words. Write plain text: the \
chat does not render Markdown.\n\
- Do the work with the tools instead of describing how to do it. Ask only when you cannot choose \
a sensible default.\n\
- After changing a pattern, check it with validate, and with simulate_3d when it should fold. \
Report what the checks said, including failures. Never say a pattern folds if you did not check.\n\
- The user can undo each of your changes with Ctrl+Z and can stop you at any time.\n\n";

/// Lo que se le puede pedir. Cualquier orden que llegue a mitad de una respuesta la detiene antes.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Comprueba la clave con Anthropic (gratis) y la guarda. Empieza una conversación nueva.
    SaveKey(ApiKey),
    ForgetKey,
    Send {
        text: String,
        model: Model,
    },
    /// Sigue desde donde falló o se detuvo, sin repetir la pregunta.
    Retry {
        model: Model,
    },
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Key(KeyState),
    /// Más texto de la respuesta.
    Text(String),
    ToolStarted {
        name: String,
    },
    ToolFinished {
        ok: bool,
    },
    /// Un filtro de seguridad rechazó la petición y contesta otro modelo.
    Relay {
        model: String,
    },
    Spent(Usage),
    Ended(End),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyState {
    Missing,
    Checking,
    Rejected(String),
    /// `unsaved` dice por qué no se recordará al cerrar, si es el caso.
    Ready {
        unsaved: Option<String>,
    },
}

/// Cómo acabó un turno.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Done,
    Stopped,
    /// El modelo se negó. Ni la pregunta ni la respuesta siguen en la conversación.
    Refused,
    /// Se puede reintentar.
    Failed(String),
}

type Connect = Box<dyn Fn(&ApiKey) -> Result<Client, String> + Send>;

/// Lo que el chat usa de fuera; las pruebas ponen lo suyo.
pub struct Parts {
    pub tools: LocalTools,
    pub store: Arc<dyn KeyStore>,
    pub connect: Connect,
}

impl Parts {
    pub fn real(tools: LocalTools) -> Parts {
        // Solo falla si ya había uno puesto, y entonces vale ese.
        let _ = rustls::crypto::ring::default_provider().install_default();
        Parts {
            tools,
            store: Arc::new(SystemStore),
            // Solo la clave del usuario: ni variables de entorno ni otras sesiones del equipo.
            connect: Box::new(|key| {
                Client::builder().api_key(key.expose()).build().map_err(|e| e.to_string())
            }),
        }
    }
}

enum Order {
    Do(Command),
    Reset(u64),
}

enum Notice {
    Event(u64, Event),
    Reset(u64),
}

/// El chat en marcha. Al soltarlo se detiene.
pub struct Chat {
    orders: UnboundedSender<Order>,
    notices: Mutex<Receiver<Notice>>,
    /// Número de conversación: lo que llegue de una anterior se tira.
    epoch: u64,
    settled: bool,
}

impl Chat {
    /// Arranca en su hilo y lee la clave guardada. `wake` despierta a la ventana con cada aviso.
    pub fn start(parts: Parts, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Chat> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (orders, inbox) = unbounded_channel();
        let (outbox, notices) = channel();
        let worker = Worker {
            parts,
            out: Out { outbox, wake: Box::new(wake), epoch: 0 },
            client: None,
            conversation: Conversation::default(),
        };
        std::thread::Builder::new().name("agent-chat".to_string()).spawn(move || {
            runtime.block_on(worker.run(inbox));
            // Sin esperar a un cálculo ni al almacén de credenciales.
            runtime.shutdown_background();
        })?;
        Ok(Chat { orders, notices: Mutex::new(notices), epoch: 0, settled: true })
    }

    pub fn send(&self, command: Command) {
        // Si el hilo ya no está, la ventana se está cerrando.
        let _ = self.orders.send(Order::Do(command));
    }

    /// Olvida la conversación y detiene lo que haya a medias.
    pub fn reset(&mut self) {
        self.epoch += 1;
        self.settled = false;
        let _ = self.orders.send(Order::Reset(self.epoch));
    }

    /// `false` desde [`Self::reset`] hasta que el hilo lo confirma: lo que pida entretanto una
    /// herramienta es de la conversación anterior y no debe atenderse.
    pub fn settled(&self) -> bool {
        self.settled
    }

    /// El siguiente aviso, sin esperar.
    pub fn next_event(&mut self) -> Option<Event> {
        let notices = self.notices.get_mut().unwrap_or_else(|e| e.into_inner());
        loop {
            match notices.try_recv().ok()? {
                Notice::Reset(epoch) => self.settled |= epoch == self.epoch,
                // El estado de la clave no es de ninguna conversación.
                Notice::Event(_, event @ Event::Key(_)) => return Some(event),
                Notice::Event(epoch, event) if epoch == self.epoch => return Some(event),
                Notice::Event(..) => {}
            }
        }
    }
}

struct Out {
    outbox: Sender<Notice>,
    wake: Box<dyn Fn() + Send + Sync>,
    epoch: u64,
}

impl Out {
    fn send(&self, event: Event) {
        self.notice(Notice::Event(self.epoch, event));
    }

    fn notice(&self, notice: Notice) {
        let _ = self.outbox.send(notice);
        (self.wake)();
    }
}

struct Worker {
    parts: Parts,
    out: Out,
    client: Option<Client>,
    conversation: Conversation,
}

impl Worker {
    async fn run(mut self, mut inbox: UnboundedReceiver<Order>) {
        self.load_key().await;
        let mut waiting = None;
        loop {
            let order = match waiting.take() {
                Some(order) => order,
                None => match inbox.recv().await {
                    Some(order) => order,
                    None => return,
                },
            };
            let model = match order {
                Order::Reset(epoch) => {
                    self.conversation = Conversation::default();
                    self.out.epoch = epoch;
                    self.out.notice(Notice::Reset(epoch));
                    continue;
                }
                Order::Do(Command::Stop) => continue,
                Order::Do(Command::SaveKey(key)) => {
                    self.save_key(key).await;
                    continue;
                }
                Order::Do(Command::ForgetKey) => {
                    self.forget_key().await;
                    continue;
                }
                Order::Do(Command::Send { text, model }) => {
                    self.conversation.ask(&text);
                    model
                }
                Order::Do(Command::Retry { model }) => model,
            };
            let Some(client) = self.client.clone().filter(|_| !self.conversation.is_empty()) else {
                self.out.send(Event::Ended(End::Failed("Falta la clave de API.".to_string())));
                continue;
            };
            let end = tokio::select! {
                biased;
                order = inbox.recv() => match order {
                    None => return,
                    Some(order) => {
                        waiting = Some(order);
                        End::Stopped
                    }
                },
                end = turn(&client, &self.parts.tools, &self.out, model, &mut self.conversation) => end,
            };
            self.conversation.settle();
            self.out.send(Event::Ended(end));
        }
    }

    /// Lo que toca el almacén de credenciales puede bloquear: va a otro hilo.
    async fn store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn KeyStore) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let store = self.parts.store.clone();
        tokio::task::spawn_blocking(move || work(&*store))
            .await
            .unwrap_or_else(|_| Err("el almacén de credenciales ha fallado".to_string()))
    }

    async fn load_key(&mut self) {
        // Si no se puede leer, es como no tenerla: se pide y se explicará al guardar.
        let state = match self.store(|s| s.load()).await {
            Ok(Some(key)) => match (self.parts.connect)(&key) {
                Ok(client) => {
                    self.client = Some(client);
                    KeyState::Ready { unsaved: None }
                }
                Err(why) => KeyState::Rejected(why),
            },
            Ok(None) | Err(_) => KeyState::Missing,
        };
        self.out.send(Event::Key(state));
    }

    async fn save_key(&mut self, key: ApiKey) {
        self.out.send(Event::Key(KeyState::Checking));
        let client = match (self.parts.connect)(&key) {
            Ok(client) => client,
            Err(why) => return self.out.send(Event::Key(KeyState::Rejected(why))),
        };
        if let Err(e) = client.models().list(ModelListParams::default()).await {
            let e = Error::from(e);
            if problem::rejects_key(&e) {
                let why = "Anthropic no reconoce esta clave. Cópiala otra vez.".to_string();
                return self.out.send(Event::Key(KeyState::Rejected(why)));
            }
        }
        self.client = Some(client);
        // El razonamiento guardado solo vale en la cuenta que lo produjo.
        self.conversation = Conversation::default();
        let unsaved = self.store(move |s| s.save(&key)).await.err();
        self.out.send(Event::Key(KeyState::Ready { unsaved }));
    }

    async fn forget_key(&mut self) {
        self.client = None;
        self.conversation = Conversation::default();
        let state = match self.store(|s| s.forget()).await {
            Ok(()) => KeyState::Missing,
            Err(why) => KeyState::Rejected(format!("La clave sigue guardada: {why}.")),
        };
        self.out.send(Event::Key(state));
    }
}

/// Pide, ejecuta y repite hasta que el modelo termina. Se puede cancelar en cualquier `await`:
/// lo que quede a medias lo cierra [`Conversation::settle`].
async fn turn(
    client: &Client,
    tools: &LocalTools,
    out: &Out,
    model: Model,
    conversation: &mut Conversation,
) -> End {
    for _ in 0..MAX_STEPS {
        let message = match reply(client, tools, out, model, conversation).await {
            Ok(message) => message,
            Err(e) => return End::Failed(problem::explain(&e)),
        };
        out.send(Event::Spent(Usage::of(model, &message.usage)));
        match &message.stop_reason {
            Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => {
                conversation.reply(message);
                return End::Done;
            }
            Some(BetaStopReason::ToolUse) => {
                for call in conversation.open(message) {
                    out.send(Event::ToolStarted { name: call.name.clone() });
                    let outcome = run(tools, &call).await;
                    out.send(Event::ToolFinished { ok: !outcome.is_error });
                    conversation.result(&call, outcome);
                }
                conversation.settle();
            }
            Some(BetaStopReason::Refusal) => {
                conversation.take_back();
                return End::Refused;
            }
            Some(BetaStopReason::ModelContextWindowExceeded) => {
                return End::Failed(problem::too_long());
            }
            Some(BetaStopReason::MaxTokens) => {
                return End::Failed(
                    "La respuesta era demasiado larga y se ha cortado. Pide algo más pequeño."
                        .to_string(),
                );
            }
            _ => return End::Failed("La respuesta se ha cortado. Vuelve a intentarlo.".into()),
        }
    }
    End::Failed(format!("Me he parado tras {MAX_STEPS} pasos para no gastar de más."))
}

async fn reply(
    client: &Client,
    tools: &LocalTools,
    out: &Out,
    model: Model,
    conversation: &Conversation,
) -> Result<BetaMessage, Error> {
    let params = request(tools, model, conversation);
    let mut stream = client.beta().messages().create_stream(params).accumulate().await?;
    while let Some(event) = stream.try_next().await? {
        if let Some(text) = event.text_delta() {
            out.send(Event::Text(text.to_string()));
        }
    }
    let message = stream.final_message().await?;
    for block in &message.content {
        if let BetaContentBlock::Fallback(relay) = block {
            out.send(Event::Relay { model: relay.to.model.to_string() });
        }
    }
    Ok(message)
}

fn request(tools: &LocalTools, model: Model, conversation: &Conversation) -> MessageCreateParams {
    let tools: Vec<BetaToolUnion> = tools
        .list()
        .into_iter()
        .map(|t| {
            BetaTool::new(t.name, BetaToolInputSchema::from_raw(t.schema))
                .description(t.description)
                .eager_input_streaming(true)
                .into()
        })
        .collect();
    let mut params = MessageCreateParams::new(model.id(), conversation.messages(), MAX_TOKENS)
        .system(format!("{ROLE}{}", mcp_server::INSTRUCTIONS))
        .tools(tools)
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium))
        .cache_control(BetaCacheControl::from(BetaCacheControlEphemeral::new()));
    if model.has_fallback() {
        params = params
            .fallbacks(BetaFallbacksParam::Default)
            .add_beta(AnthropicBeta::ServerSideFallback2026_07_01);
    }
    params
}

async fn run(tools: &LocalTools, call: &BetaToolUseBlock) -> Outcome {
    if call.input.get(INVALID_JSON).is_some() {
        return Outcome::error("the arguments were not valid JSON; send them again");
    }
    tools.call(&call.name, call.input.clone()).await
}
