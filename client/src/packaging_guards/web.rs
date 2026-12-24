//! Guardas de `.github/workflows/web.yml` (change `web-beta`): la web se publica solo a mano, solo
//! desde `main`, compilada para su subcarpeta, y quien compila no puede publicar.

use super::{
    muta, read, wf_channel, wf_comprueba_acciones_fijadas, wf_comprueba_permisos,
    wf_comprueba_runners_hospedados, wf_comprueba_sin_secretos, wf_comprueba_toolchain,
    wf_comprueba_versiones_rust, wf_job, wf_lines, wf_top, WF_CI,
};

const WF_WEB: &str = ".github/workflows/web.yml";
const BUILD: &str = "run: trunk build --release --locked --public-url /origami-patterns/";

fn solo_a_mano(wf: &str) -> Result<(), String> {
    let on = wf_top(wf).into_iter().find(|(k, _)| k == "on").ok_or("falta `on:`")?.1;
    let events: Vec<_> = on.lines().skip(1).map(str::trim).collect();
    if on.lines().next() != Some("on:") || events != ["workflow_dispatch:"] {
        return Err(format!("solo `workflow_dispatch`, hay: {on}"));
    }
    Ok(())
}

fn solo_desde_main(wf: &str) -> Result<(), String> {
    if !wf_job(wf, "build")?.lines().any(|l| l == "    if: github.ref == 'refs/heads/main'") {
        return Err("`build` debe exigir `main`".into());
    }
    if !wf_job(wf, "deploy")?.lines().any(|l| l == "    needs: build") {
        return Err("`deploy` debe esperar a `build`".into());
    }
    Ok(())
}

fn compila_para_la_subcarpeta(wf: &str) -> Result<(), String> {
    let build = wf_job(wf, "build")?;
    if !build.lines().any(|l| l.trim() == BUILD) {
        return Err(format!("falta `{BUILD}`"));
    }
    if !build.contains("grep -q \"_bg.wasm', $size, initializer\" index.html") {
        return Err("falta comprobar el tamano real de la descarga (la barra de carga)".into());
    }
    Ok(())
}

fn quien_compila_no_publica(wf: &str) -> Result<(), String> {
    let (build, deploy) = (wf_job(wf, "build")?, wf_job(wf, "deploy")?);
    if build.contains("permissions:") {
        return Err("`build` no puede subir sus permisos".into());
    }
    if deploy.contains("run:") || deploy.contains("actions/checkout") {
        return Err("`deploy` no ejecuta codigo del repositorio".into());
    }
    if !deploy.contains("name: github-pages") {
        return Err("`deploy` va en el entorno `github-pages`".into());
    }
    Ok(())
}

/// La linea con la suma de Trunk: la misma en los dos workflows.
fn suma_de_trunk(wf: &str) -> Option<String> {
    wf_lines(wf)
        .into_iter()
        .find(|l| l.contains("/tmp/trunk.tar.gz\" | sha256sum"))
        .map(|l| l.trim().to_string())
}

/// GARANTIZA: `web.yml` cumple sus reglas y las comunes, y cada regla propia sabe fallar.
#[test]
fn la_web_se_publica_a_mano_desde_main_y_para_su_subcarpeta() {
    let wf = read(WF_WEB);
    let ok = |r: Result<(), String>| r.unwrap_or_else(|e| panic!("{WF_WEB}: {e}"));
    ok(solo_a_mano(&wf));
    ok(solo_desde_main(&wf));
    ok(compila_para_la_subcarpeta(&wf));
    ok(quien_compila_no_publica(&wf));
    ok(wf_comprueba_permisos(&wf));
    ok(wf_comprueba_runners_hospedados(&wf));
    ok(wf_comprueba_acciones_fijadas(&wf));
    ok(wf_comprueba_sin_secretos(&wf));
    ok(wf_comprueba_versiones_rust(&wf, &wf_channel()));
    ok(wf_comprueba_toolchain(&wf, &wf_channel()));
    let sum = suma_de_trunk(&wf);
    assert!(sum.is_some() && sum == suma_de_trunk(&read(WF_CI)), "Trunk: la misma suma que el CI");

    assert!(solo_a_mano(&muta(&wf, "workflow_dispatch:", "push:")).is_err());
    assert!(solo_desde_main(&muta(&wf, "refs/heads/main", "refs/heads/staging")).is_err());
    assert!(solo_desde_main(&muta(&wf, "needs: build", "needs: []")).is_err());
    assert!(compila_para_la_subcarpeta(&muta(&wf, " --public-url /origami-patterns/", "")).is_err());
    assert!(compila_para_la_subcarpeta(&muta(&wf, "grep -q", "echo")).is_err());
    assert!(quien_compila_no_publica(&muta(&wf, "name: github-pages", "name: otro")).is_err());
    assert!(quien_compila_no_publica(&muta(&wf, "id: deploy", "run: ls")).is_err());
}
