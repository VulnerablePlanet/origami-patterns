//! Las herramientas que ve el agente.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_tools::compute::{self, FigureRequest, GenerateRequest, SketchRequest};
use agent_tools::edit::{apply_edits, EditOp};
use agent_tools::figure::{self, FigureQuery};
use agent_tools::fold::{self, FoldStep};
use agent_tools::motion::LastMotion;
use agent_tools::picture::{self, PictureRequest};
use agent_tools::repair;
use agent_tools::tree::{self, SkeletonRequest, TreeEditRequest};
use agent_tools::view::{document_view, revision, tree_view, DocumentQuery};
use agent_tools::{ErrorCode, ToolError};
use base64::Engine;
use editor_core::document::{EditorDocument, ElementId};
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ServerHandler};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Mutex, Semaphore};

use crate::bridge::{Bridge, BuildState, Commit, FoldState, Request, Session, Snapshot};
use crate::states::States;

/// Cómo usar las herramientas, para el modelo.
pub const INSTRUCTIONS: &str = "\
Origami Patterns: a crease pattern editor the user has open right now. Every change shows up in \
their window immediately and is one undo step.\n\
- Start with get_document. It returns the paper size, a page of lines and a revision.\n\
- Coordinates are paper units, origin bottom-left, y up. Points snap to existing vertices, so \
rounded coordinates are fine.\n\
- Send many edits in ONE edit_document call: it is atomic and a single undo step.\n\
- Pass expected_revision when an edit depends on what you read. On a conflict error, read again \
and redo it: the user or another agent changed the pattern.\n\
- To design a figure (animal, insect, person), the tree comes first and the user reviews it:\n\
  1. Draw it with sketch_figure.\n\
  2. Tell the user the parts and lengths you chose and why, and that they can correct them in the \
Tree tab, ask you for changes, or tell you to go on. Then STOP and wait for their answer: do not \
call design_from_tree in the same turn. Skip the wait only if they asked not to be consulted.\n\
  3. If they ask for changes, retouch the tree with edit_tree: it keeps the rest, including \
their corrections. Read the names in tree of get_document. Use sketch_figure again only for a \
different figure.\n\
  4. When they agree, call design_from_tree WITHOUT parts, so it uses the tree with their \
corrections. The result already has mountains and valleys and folds flat.\n\
  5. STOP again at the 2D pattern: tell the user how it came out and ask whether they want to add \
or correct something, such as scales or texture, or fold it in 3D. Do not call simulate_3d in the \
same turn that changed the pattern; wait for their answer.\n\
- The skeleton decides whether the model is recognizable, so think about the real anatomy before \
drawing it:\n\
  1. Body: \"body\" is the shoulders. Give the trunk its own bone from \"body\" to \"hips\", then hang \
the front legs from \"body\" and the hind legs and tail from \"hips\". Never hang all the legs from \
one point.\n\
  2. Proportions: compare every length with the trunk of the real animal and exaggerate what \
identifies it (a pangolin's tail is longer than its trunk, a giraffe's neck, a rabbit's ears).\n\
  3. Tips: only what sticks out of the silhouette. Scales, fur, feathers, stripes, eyes, claws \
and toes are surface detail, never tips. Most animals need 5 to 8; each extra tip makes \
everything smaller and the folding much slower, so go above 10 only if the figure really has them \
(an insect).\n\
Lengths: small whole numbers, the shortest part 1. Fractions like 0.4 or 1.6 need a finer grid, \
so a smaller figure with many more layers.\n\
Example, a pangolin: [{\"name\":\"head\",\"length\":2},{\"name\":\"front leg\",\"length\":2,\"pair\":true},\
{\"name\":\"hips\",\"length\":3},{\"name\":\"hind leg\",\"from\":\"hips\",\"length\":2,\"pair\":true},\
{\"name\":\"tail\",\"from\":\"hips\",\"length\":5}]\n\
- Texture and shaping (scales, armor plates, segments, feathers, ribs, a pointed snout, bent legs) \
are yours to invent for each figure, like a folder with the paper in hand. There are no presets, \
and none is needed: fold_figure folds the FOLDED figure along any line, any layers, as many times \
as you want.\n\
  1. Plan it before design_from_tree: every pleat hides twice its depth, so lengthen the part, or \
widen the body, by what the texture will eat.\n\
  2. Look: read_figure gives the figure in numbers (tips, width and layers along it, what is on \
top), and view_picture with what=folded, if you have it, shows it. From the front and from the back. Decide what the texture \
must say about THIS animal: where it starts and ends, which way it overlaps, how its size changes \
from neck to tail. Uneven spacing, depth and angle look alive; equal ones look like a machine.\n\
  3. Fold a few, look again, correct. A pleat is a fold and then folding back what moved \
(pieces \"last\"). Pleats that cross in two directions make scales: square if they cross at 90 \
degrees, diamonds if they are oblique, plates if one direction is much wider. Reverse folds and \
sinks (direction \"any\") narrow, bend or blunt a tip.\n\
  4. If the paper would cross itself, the error says which fold and which layers. Think why, as a \
folder would: something is trapped. Fold it earlier, choose other pieces or shape it another way.\n\
  5. Twists, squashes and other folds that no single line makes: draw their creases on the paper \
with edit_document, assign_folds, and read the figure to see if it is what you wanted.\n\
  Thick stacks cannot be folded with real paper: tell the user the most_layers you reach. If a \
result has a warning about thickness, tell them BEFORE folding any texture, and offer to simplify the \
tree (whole-number lengths, fewer tips, shorter legs) or to texture only where there are few layers. If a fold does not \
finish in time, do not insist with small variations.\n\
- For an animal with a broad back (pangolin, turtle, beetle) set body_width; without it every part, \
the trunk too, folds into a narrow strip. The head and the tail come out as wide as the body: say so, \
and tell the user if made_longer lists a part. The width changes the thickness more than anything \
else: other_widths in the result gives the layers and the size of the same figure with other widths \
(null = narrow). If one is much thinner, above all before a texture, propose it to the user.\n\
- Rows across a wide back (scales, plates, segments) can be planned before folding: each of the ridges in \
design_from_tree, 4 at most, reserves paper for one, so the back gets few extra layers, while pleating the \
finished figure crosses every layer. You decide which bones, where and how high: heights and gaps that \
change along the body look alive. Lengthen the trunk by twice their heights. The sides keep their \
length, so they stick out past the back by sides_past_back: tell the user. It is thicker again if they \
are folded in. Cross the rows with lengthwise pleats (fold_figure) to break them into scales. For many \
small rows, pleat the figure instead.\n\
- To copy a figure from a picture: draw_tree puts the joints where they are in the picture and \
the user corrects them over it. Let them review it before design_from_tree without parts.\n\
- If assign_folds fails on a pattern that is drawn or imported, call suggest_fixes: it finds the \
creases that are missing, the reference lines that should fold and the points off the grid. Tell \
the user what it proposes and accept_fixes what they want, then assign_folds again.\n\
- To make lines exactly parallel, symmetric or at an angle, use constrain in edit_document instead \
of computing coordinates.\n\
- Put separate things (texture, construction lines) in their own layer, with add_layer in \
edit_document. The layers the user locked are theirs: never ask to work around them.\n\
- To compare variants of a texture: fold_figure with dry_run=true gives the figure it would leave, \
and history with action=restore goes back to any earlier revision in one call.\n\
- Before a risky edit, try it with edit_document and dry_run=true: it shows the problems it would \
cause without touching the pattern.\n\
- To work on one part of the figure, flaps in get_document gives its region of the paper: pass it \
as region to read only its lines. Flaps disappear once lines are moved, added or removed.\n\
- If you have view_picture, look at the result after drawing or designing, zoomed into the part \
that matters. The picture shows proportions and mistakes at a glance; take exact coordinates and \
ids from get_document. what=motion shows how the paper moves and the volume it has half folded: \
look at several moments and angles when the order of the folds or the shape in 3D matters.\n\
- When the user says \"this\", look at session.selected in get_document.\n\
- For tessellations use generate_pattern. For patterns you draw yourself: edit_document, then \
assign_folds, then validate. simulate_3d folds any of them in the user's window, once the user agrees.\n\
- An error with retryable=false will fail again with the same arguments.";

/// Cálculos pesados a la vez, entre todos los agentes: el resto de la máquina es del usuario.
const HEAVY_JOBS: usize = 2;
/// Reintentos de una edición SIN revisión exigida cuando el usuario toca el dibujo entre medias.
const EDIT_ATTEMPTS: usize = 5;
/// Desde que se pide un diseño, hasta cuándo se comparan otros anchos del cuerpo.
const COMPARE_UNTIL: Duration = Duration::from_secs(8);
const POLL: Duration = Duration::from_millis(200);
/// La única que contesta con una imagen: a un modelo que no las ve no se le ofrece.
pub(crate) const SHOWS: &str = "view_picture";
/// Lecturas que se espera a que empiece el plegado tras construir el modelo.
const FOLD_STARTS: usize = 15;

#[derive(Clone)]
pub(crate) struct Tools {
    shared: Arc<Shared>,
    tool_router: ToolRouter<Self>,
}

struct Shared {
    bridge: Bridge,
    /// Las ediciones de varios agentes van de una en una: leer, aplicar y escribir sin pisarse.
    edits: Mutex<()>,
    states: std::sync::Mutex<States>,
    motion: Arc<LastMotion>,
    heavy: Arc<Semaphore>,
    compute_timeout: Duration,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditArgs {
    /// Applied in order, all or nothing.
    operations: Vec<EditOp>,
    /// true = change nothing: only report the problems the edit would cause and fix.
    #[serde(default)]
    dry_run: bool,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenerateArgs {
    pattern: GenerateRequest,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DesignArgs {
    #[serde(default)]
    figure: FigureRequest,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SketchArgs {
    figure: SketchRequest,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkeletonArgs {
    skeleton: SkeletonRequest,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TreeEditArgs {
    changes: TreeEditRequest,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssignArgs {
    /// true = also recompute the mountains and valleys that came decided in an imported file.
    /// Only if the normal call fails and the user agrees: it discards what the author chose.
    #[serde(default)]
    ignore_imported: bool,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FoldArgs {
    /// One after another, all or nothing. Coordinates stay put during the call; if view_moved is true
    /// in the result, look again before the next one.
    folds: Vec<FoldStep>,
    /// true = change nothing: tell whether it folds and, in figure, what read_figure would say after.
    #[serde(default)]
    dry_run: bool,
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FixArgs {
    /// The numbers from suggest_fixes, all or nothing.
    numbers: Vec<usize>,
    /// Required: the revision suggest_fixes returned. The numbers only mean something there.
    expected_revision: String,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RevisionArgs {
    /// Fail with a conflict unless the document still has this revision.
    #[serde(default)]
    expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistoryArgs {
    action: HistoryAction,
    /// Required: the history is shared with the user, so say which state you are undoing.
    expected_revision: String,
    /// Only for restore: a revision that one of your changes returned, or that it started from.
    #[serde(default)]
    to_revision: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub(crate) enum HistoryAction {
    Undo,
    Redo,
    /// Go back to to_revision in one step.
    Restore,
}

type Answer = Result<CallToolResult, CallToolResult>;

enum Wait {
    Computing,
    /// Construido, y del plegado aún no se sabe nada.
    Starting,
    Done,
}

fn waiting(session: &Session) -> Wait {
    match (&session.simulation, session.fold.as_ref().map(|f| f.state)) {
        (BuildState::Computing, _) => Wait::Computing,
        (BuildState::Built | BuildState::Warning(_), None) => Wait::Starting,
        (BuildState::Built | BuildState::Warning(_), Some(FoldState::Computing)) => Wait::Computing,
        _ => Wait::Done,
    }
}

#[tool_router]
impl Tools {
    pub(crate) fn new(bridge: Bridge, compute_timeout: Duration) -> Self {
        Tools {
            shared: Arc::new(Shared {
                bridge,
                edits: Mutex::new(()),
                states: Default::default(),
                motion: Arc::default(),
                heavy: Arc::new(Semaphore::new(HEAVY_JOBS)),
                compute_timeout,
            }),
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Read the open crease pattern: paper, counts, lines (paged, filterable), the tree and which area of the paper is each flap, session state (with the lines the user has selected and how the 3D folding went) and revision. Use elements=false for just the summary.",
        annotations(title = "Read pattern", read_only_hint = true, open_world_hint = false)
    )]
    pub(crate) async fn get_document(
        &self,
        Parameters(query): Parameters<DocumentQuery>,
    ) -> Answer {
        answer(async {
            let now = self.read().await?;
            let mut out = value(document_view(&now.document, &query)?);
            out["revision"] = json!(revision(&now.document));
            out["session"] = value(&now.session);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Look at a picture of the crease pattern, of the tree with what=tree, of the figure folded flat with what=folded, which also proves that the whole figure folds, or of the paper in 3D with what=motion, at any moment of the folding (fold) and from any angle (turn, tilt), with how much it stretches and crosses itself. None of them opens anything in the user's window. Zoom with region, highlight lines, number the flaps or circle the points that do not fold flat. The text next to the picture says what each number and color is, and in area which part of the paper it covers, to turn pixels into coordinates.",
        annotations(title = "Look at the pattern", read_only_hint = true, open_world_hint = false)
    )]
    pub(crate) async fn view_picture(&self, Parameters(ask): Parameters<PictureRequest>) -> Answer {
        let work = async {
            let now = self.read().await?;
            let current = revision(&now.document);
            let last = self.shared.motion.clone();
            let made = self
                .heavy(move |cancelled| {
                    let going = || !cancelled.load(Ordering::Relaxed);
                    picture::picture_again(&now.document, &ask, &last, going)
                })
                .await?;
            let mut out = value(made.notes);
            out["revision"] = json!(current);
            Ok((out, base64::engine::general_purpose::STANDARD.encode(made.png)))
        };
        match work.await {
            Ok((out, png)) => Ok(CallToolResult::success(vec![
                ContentBlock::text(out.to_string()),
                ContentBlock::image(png, "image/png"),
            ])),
            Err(e) => Err(failed(e)),
        }
    }

    #[tool(
        description = "Draw, change, move, copy, repeat, split or delete lines, or construct a fold from what it does (bring this point onto that line). Also moves lines to meet geometric rules (constrain), organizes layers, sets the grid and guides, and cuts the paper. Applies the whole batch or nothing, as one undo step. Returns the ids of new lines in order, and no_longer_folds if the pattern folded flat before and the edit broke that. With dry_run=true nothing changes and you get the problems the edit would cause (new_problems) and how many it would fix.",
        annotations(title = "Edit pattern", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn edit_document(&self, Parameters(args): Parameters<EditArgs>) -> Answer {
        answer(self.edit(args)).await
    }

    #[tool(
        description = "Start a new blank sheet of any size, or replace the pattern with a parametric one (miura, accordion, waterbomb, star). The previous pattern can be undone.",
        annotations(title = "Generate pattern", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn generate_pattern(
        &self,
        Parameters(args): Parameters<GenerateArgs>,
    ) -> Answer {
        let pattern = args.pattern;
        answer(async {
            let (saved, ()) = self
                .replace(args.expected_revision, move |from, _| {
                    let mut next = compute::generate(&pattern)?;
                    // Como en el editor: generar cambia los pliegues, no el árbol del usuario.
                    next.set_tree(from.tree().clone());
                    Ok((next, ()))
                })
                .await?;
            Ok(changed(&saved))
        })
        .await
    }

    #[tool(
        description = "Design an origami base from a stick figure: name the parts (neck, head, legs as a pair...) with their lengths and get a complete, flat-foldable crease pattern with one flap per tip, symmetric when the figure is. Replaces the current pattern (undoable). Usually takes seconds; above 10 tips it can take 10 to 30 s (limit: 45 s).",
        annotations(title = "Design from tree", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn design_from_tree(
        &self,
        Parameters(args): Parameters<DesignArgs>,
    ) -> Answer {
        let figure = args.figure;
        answer(async {
            let (saved, summary) = self
                .replace(args.expected_revision, move |doc, cancelled| {
                    let start = Instant::now();
                    let going = || !cancelled.load(Ordering::Relaxed);
                    let (made, mut summary) = compute::design_from_tree(&doc, &figure, going)?;
                    // Un diseño que ya ha tardado no se alarga más.
                    summary.other_widths =
                        compute::compare_widths(&made, summary.grid, &figure, || {
                            going() && start.elapsed() < COMPARE_UNTIL
                        });
                    Ok((made, summary))
                })
                .await?;
            let mut out = changed(&saved);
            out["design"] = value(summary);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Draw only the tree (stick figure) of a figure described by its parts, without making the crease pattern, so the user can review it in the Tree tab first. Instant. Replaces the current tree (undoable) and does not touch the creases. For a figure in a picture use draw_tree.",
        annotations(title = "Sketch figure", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn sketch_figure(&self, Parameters(args): Parameters<SketchArgs>) -> Answer {
        answer(async {
            let now = self.expect(args.expected_revision.as_deref()).await?;
            let (next, summary) = compute::sketch_figure(&now.document, &args.figure)?;
            let mut out = changed(&self.commit(now.document, next).await?);
            out["skeleton"] = value(summary);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Draw only the skeleton (stick figure) of a figure seen in a picture, each joint at its place in the picture, for the user to correct in the Tree tab. One tip for each thing that must stick out of the paper: head, legs, tail, wings, ears, horns. Include hidden limbs that the real figure has. Replaces the current skeleton (undoable) and does not touch the creases.",
        annotations(title = "Draw skeleton", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn draw_tree(&self, Parameters(args): Parameters<SkeletonArgs>) -> Answer {
        answer(async {
            let now = self.expect(args.expected_revision.as_deref()).await?;
            let picture = now.session.tree_picture;
            let (next, summary) = tree::draw_tree(&now.document, &args.skeleton, picture)?;
            let mut out = changed(&self.commit(now.document, next).await?);
            out["skeleton"] = value(summary);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Retouch the current tree by naming its parts: change a length, add, remove, move or rename; or set the width of the body. Prefer it to sketch_figure when a tree exists: it keeps everything else, including what the user corrected. Parts are named as in tree of get_document. Both sides change together unless symmetric=false. Instant, one undo step, does not touch the creases: call design_from_tree without parts afterwards.",
        annotations(title = "Retouch tree", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn edit_tree(&self, Parameters(args): Parameters<TreeEditArgs>) -> Answer {
        answer(async {
            let now = self.expect(args.expected_revision.as_deref()).await?;
            let next = tree::edit_tree(&now.document, &args.changes)?;
            let saved = self.commit(now.document, next).await?;
            let mut out = changed(&saved);
            out["tree"] = value(tree_view(&saved.document));
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Compute mountains and valleys for all creases so the pattern folds flat. If it is impossible, the error lists in problems the points to correct, as validate does: fix them with edit_document and call it again. May take up to a minute on large patterns.",
        annotations(title = "Assign folds", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn assign_folds(&self, Parameters(args): Parameters<AssignArgs>) -> Answer {
        let ignore = args.ignore_imported;
        answer(async {
            let (saved, summary) = self
                .replace(args.expected_revision, move |doc, cancelled| {
                    compute::assign_folds(&doc, ignore, || !cancelled.load(Ordering::Relaxed))
                })
                .await?;
            let mut out = changed(&saved);
            out["assignment"] = value(summary);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Read the figure folded flat, in numbers: where each tip ended up, its width and layers of paper at several slices, and the sheets on top seen from one side, each with a point on the figure and the same point on the paper. A sheet is one layer: its layers_in_stack counts all the paper there, from front to back, and folding at that point may move all of it. fold_figure uses these coordinates. Use it to plan texture or shaping and to check the result.",
        annotations(
            title = "Read the folded figure",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    pub(crate) async fn read_figure(&self, Parameters(ask): Parameters<FigureQuery>) -> Answer {
        answer(async {
            let now = self.read().await?;
            let current = revision(&now.document);
            let read = move |cancelled: &AtomicBool| {
                figure::read_figure(&now.document, &ask, || !cancelled.load(Ordering::Relaxed))
            };
            let mut out = value(self.heavy(read).await.map_err(too_thick)?);
            out["revision"] = json!(current);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Fold the already folded figure along any line, as with the paper in your hands, and get the creases that leaves on the pattern: pleats, scales, segments, reverse folds, sinks, narrowing, bending. Coordinates are those of read_figure. What moves are whole pieces: all the paper beyond the line that hangs together; steps says how many there were and where they ended up. The whole figure is checked: if the paper would cross itself nothing changes, and the error says at which fold and which layers clash. One undo step.",
        annotations(title = "Fold the figure", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn fold_figure(&self, Parameters(args): Parameters<FoldArgs>) -> Answer {
        let FoldArgs { folds, dry_run, expected_revision } = args;
        let tried = folds.clone();
        let work = move |doc: EditorDocument, cancelled: &AtomicBool| {
            fold::fold_figure(&doc, &folds, || !cancelled.load(Ordering::Relaxed))
        };
        answer(async {
            if dry_run {
                let now = self.expect(expected_revision.as_deref()).await?;
                let current = revision(&now.document);
                let trial = move |cancelled: &AtomicBool| {
                    fold::try_fold(&now.document, &tried, || !cancelled.load(Ordering::Relaxed))
                };
                let (summary, figure) = self.heavy(trial).await.map_err(too_thick)?;
                return Ok(json!({ "applied": false, "revision": current,
                    "folded": value(summary), "figure": value(figure) }));
            }
            let (saved, summary) =
                self.replace(expected_revision, work).await.map_err(too_thick)?;
            let mut out = changed(&saved);
            out["folded"] = value(summary);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Check that the lines form a closed pattern and that every vertex folds flat locally (Kawasaki, Maekawa, layer order). Each failing point lists its lines counter-clockwise (id, kind, direction in degrees) and the sectors between them. For kawasaki, angle_error is how far the alternate sectors are from adding up, and needed_direction is where any ONE of those lines would have to point to fix that vertex. Passing is necessary, not proof that the whole pattern folds.",
        annotations(title = "Validate", read_only_hint = true, open_world_hint = false)
    )]
    pub(crate) async fn validate(&self, Parameters(args): Parameters<RevisionArgs>) -> Answer {
        answer(async {
            let now = self.expect(args.expected_revision.as_deref()).await?;
            let current = revision(&now.document);
            let mut out = value(self.heavy(move |_| Ok(compute::validate(&now.document))).await?);
            out["revision"] = json!(current);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Find what a drawn or imported pattern needs before it can fold flat, without changing it: creases that are missing, reference lines that should be folds, or points to move onto the grid. completion tells whether the missing creases were found. Accept them by number with accept_fixes.",
        annotations(title = "Suggest fixes", read_only_hint = true, open_world_hint = false)
    )]
    pub(crate) async fn suggest_fixes(&self, Parameters(args): Parameters<RevisionArgs>) -> Answer {
        answer(async {
            let now = self.expect(args.expected_revision.as_deref()).await?;
            let current = revision(&now.document);
            let search = move |cancelled: &AtomicBool| {
                repair::suggest_fixes(&now.document, || !cancelled.load(Ordering::Relaxed))
            };
            let mut out = value(self.heavy(search).await?);
            out["revision"] = json!(current);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Apply fixes from suggest_fixes by number, all together as one undo step. One with needs_snap also needs the snap_to_grid fix. New creases have no mountain or valley yet: call assign_folds afterwards.",
        annotations(title = "Accept fixes", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn accept_fixes(&self, Parameters(args): Parameters<FixArgs>) -> Answer {
        let numbers = args.numbers;
        answer(async {
            let (saved, summary) = self
                .replace(Some(args.expected_revision), move |doc, cancelled| {
                    let going = || !cancelled.load(Ordering::Relaxed);
                    repair::accept_fixes(&doc, &numbers, going)
                })
                .await?;
            let mut out = changed(&saved);
            out["accepted"] = value(summary);
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Undo or redo one step of the editor history (shared with the user), or restore the pattern as it was at an earlier revision, however many steps back: try a variant, go back, try another, and restore the best. Restoring is a new step, so it can be undone too. It is refused if the user has changed the drawing since then.",
        annotations(title = "Undo / redo", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn history(&self, Parameters(args): Parameters<HistoryArgs>) -> Answer {
        answer(async {
            let now = self.expect(Some(&args.expected_revision)).await?.document;
            let base = Box::new(now.clone());
            let request = match args.action {
                HistoryAction::Undo => Request::Undo { base },
                HistoryAction::Redo => Request::Redo { base },
                HistoryAction::Restore => {
                    let wanted = args.to_revision.as_deref().ok_or_else(|| {
                        ToolError::invalid("restore necesita to_revision: a qué revisión volver")
                    })?;
                    let old = self.states().back_to(wanted, &now)?;
                    return Ok(changed(&self.commit(now, old).await?));
                }
            };
            let saved = self.shared.bridge.ask(request).await?;
            self.states().changed(&now, &saved.document);
            Ok(changed(&saved))
        })
        .await
    }

    #[tool(
        description = "Only when the user has agreed to go from the 2D pattern to 3D. Fold the pattern in the 3D view of the user's window and wait for the result, in session.fold: complete, partial (the figure is right but not all the movement could be computed), unavailable (too hard to compute; not an error of the pattern) or pattern_error (it does not fold flat; places says where). motion tells how many stages are approximate, how much the paper crosses itself and how much it stretches. If fold.state is still 'computing', it goes on in the window: tell the user, and look later with get_document and elements=false.",
        annotations(title = "Simulate in 3D", destructive_hint = false, open_world_hint = false)
    )]
    pub(crate) async fn simulate_3d(&self, Parameters(args): Parameters<RevisionArgs>) -> Answer {
        answer(async {
            let base = Box::new(self.expect(args.expected_revision.as_deref()).await?.document);
            let mut now = self.shared.bridge.ask(Request::Simulate { base }).await?;
            let deadline = tokio::time::Instant::now() + self.shared.compute_timeout;
            // Del «construido» al primer aviso del plegado pasan unos fotogramas.
            let mut grace = FOLD_STARTS;
            while tokio::time::Instant::now() < deadline {
                match waiting(&now.session) {
                    Wait::Done => break,
                    Wait::Starting if grace == 0 => break,
                    Wait::Starting => grace -= 1,
                    Wait::Computing => {}
                }
                tokio::time::sleep(POLL).await;
                now = self.read().await?;
            }
            Ok(json!({ "revision": revision(&now.document), "session": value(&now.session) }))
        })
        .await
    }
}

impl Tools {
    pub(crate) fn list(&self) -> Vec<rmcp::model::Tool> {
        self.tool_router.list_all()
    }

    async fn read(&self) -> Result<Snapshot, ToolError> {
        self.shared.bridge.ask(Request::Read).await
    }

    async fn expect(&self, expected: Option<&str>) -> Result<Snapshot, ToolError> {
        let now = self.read().await?;
        if let Some(expected) = expected {
            let current = revision(&now.document);
            if current != expected {
                return Err(ToolError::conflict(&current));
            }
        }
        Ok(now)
    }

    async fn commit(
        &self,
        base: EditorDocument,
        next: EditorDocument,
    ) -> Result<Snapshot, ToolError> {
        let from = base.clone();
        let saved =
            self.shared.bridge.ask(Request::Commit(Box::new(Commit { base, next }))).await?;
        self.states().changed(&from, &saved.document);
        Ok(saved)
    }

    fn states(&self) -> std::sync::MutexGuard<'_, States> {
        self.shared.states.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// El cambio sobre una copia, y qué fallos trae. No pide turno para escribir: no escribe.
    async fn try_edit(&self, args: EditArgs) -> Result<Value, ToolError> {
        let now = self.expect(args.expected_revision.as_deref()).await?;
        let current = revision(&now.document);
        let trial = self
            .heavy(move |_| {
                let (next, _) = apply_edits(&now.document, &args.operations)?;
                Ok(compute::compare(&now.document, &next))
            })
            .await?;
        let mut out = value(trial);
        out["applied"] = json!(false);
        out["revision"] = json!(current);
        Ok(out)
    }

    async fn edit(&self, args: EditArgs) -> Result<Value, ToolError> {
        if args.dry_run {
            return self.try_edit(args).await;
        }
        let _turn = self.shared.edits.lock().await;
        let mut attempt = 1;
        loop {
            let base = self.expect(args.expected_revision.as_deref()).await?.document;
            // En el pool de bloqueo: un lote grande sobre un patrón grande no debe parar al resto.
            let (operations, from) = (args.operations.clone(), base.clone());
            let (next, created): (_, Vec<ElementId>) =
                tokio::task::spawn_blocking(move || apply_edits(&from, &operations))
                    .await
                    .map_err(panicked)??;
            let copies = (base.clone(), next.clone());
            match self.commit(base, next).await {
                Ok(saved) => {
                    let mut out = changed(&saved);
                    out["created"] = json!(created);
                    let broke = move || compute::breaks_fold(&copies.0, &copies.1);
                    let broke = tokio::task::spawn_blocking(broke).await.map_err(panicked)?;
                    if let Some(broke) = broke {
                        out["no_longer_folds"] = value(broke);
                    }
                    return Ok(out);
                }
                Err(e)
                    if e.code == ErrorCode::Conflict
                        && args.expected_revision.is_none()
                        && attempt < EDIT_ATTEMPTS =>
                {
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Lee, calcula FUERA de la ventana y escribe solo si el documento sigue siendo el leído.
    async fn replace<T: Send + 'static>(
        &self,
        expected: Option<String>,
        work: impl FnOnce(EditorDocument, &AtomicBool) -> Result<(EditorDocument, T), ToolError>
            + Send
            + 'static,
    ) -> Result<(Snapshot, T), ToolError> {
        let now = self.expect(expected.as_deref()).await?;
        // Antes de gastar CPU en algo que no se podrá guardar.
        if now.session.read_only {
            return Err(ToolError::new(ErrorCode::ReadOnly, "el proyecto está en solo lectura"));
        }
        let from = now.document.clone();
        let (next, extra) = self.heavy(move |cancelled| work(from, cancelled)).await?;
        Ok((self.commit(now.document, next).await?, extra))
    }

    /// Un cálculo pesado, con turno y plazo. El turno se va CON el cálculo: uno que no sabe
    /// parar sigue ocupando su plaza aunque el agente ya tenga su error.
    async fn heavy<T: Send + 'static>(
        &self,
        work: impl FnOnce(&AtomicBool) -> Result<T, ToolError> + Send + 'static,
    ) -> Result<T, ToolError> {
        let turn = self.shared.heavy.clone().try_acquire_owned().map_err(|_| {
            ToolError::new(ErrorCode::Busy, "ya hay otros cálculos en marcha: espera unos segundos")
        })?;
        let cancelled = CancelOnDrop(Arc::new(AtomicBool::new(false)));
        let flag = cancelled.0.clone();
        let task = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            work(&flag)
        });
        match tokio::time::timeout(self.shared.compute_timeout, task).await {
            Ok(done) => done.map_err(panicked)?,
            Err(_) => Err(ToolError {
                retryable: false,
                ..ToolError::new(
                    ErrorCode::Timeout,
                    "el cálculo pasó del plazo; no se cambió nada. Prueba con un patrón más \
                     sencillo o pide al usuario que lo lance desde el editor.",
                )
            }),
        }
    }
}

/// Al vencer el plazo o irse el cliente, el cálculo se entera.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Un plazo vencido con la figura plegada casi siempre es por el grosor: repetirlo igual es tirar tiempo
/// y dinero.
fn too_thick(e: ToolError) -> ToolError {
    match e.code {
        ErrorCode::Timeout => ToolError {
            retryable: false,
            ..ToolError::new(
                ErrorCode::Timeout,
                "no dio tiempo a comprobar las capas: hay demasiado papel junto. No significa que no \
                 quepa, y no se cambió nada. No lo repitas igual: prueba con menos dobleces y donde haya \
                 menos capas, o explícaselo al usuario",
            )
        },
        _ => e,
    }
}

fn panicked(e: tokio::task::JoinError) -> ToolError {
    ToolError::new(ErrorCode::Internal, format!("el cálculo falló: {e}"))
}

fn value(v: impl Serialize) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// Lo mínimo tras un cambio: la revisión nueva y el recuento. El detalle, con `get_document`.
fn changed(now: &Snapshot) -> Value {
    let query = DocumentQuery { elements: Some(false), ..Default::default() };
    let counts = document_view(&now.document, &query).ok().map(|v| v.counts);
    json!({ "revision": revision(&now.document), "counts": counts })
}

/// Un fallo de la herramienta va como RESULTADO con `isError`, no como error de protocolo: así
/// el modelo lo lee y puede corregirse.
async fn answer(work: impl std::future::Future<Output = Result<Value, ToolError>>) -> Answer {
    match work.await {
        Ok(v) => Ok(CallToolResult::success(vec![ContentBlock::text(v.to_string())])),
        Err(e) => Err(failed(e)),
    }
}

fn failed(e: ToolError) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(json!({ "error": e }).to_string())])
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("origami-patterns", env!("CARGO_PKG_VERSION"))
                    .with_title("Origami Patterns"),
            )
            .with_instructions(INSTRUCTIONS)
    }
}
