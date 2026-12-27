# ADR-0020 — «Continuar con ChatGPT»: el plan del usuario en lugar de una clave

- **Estado:** aceptada (2026-12-27). Amplía el [ADR-0019](0019-proveedores-de-modelos.md).
- **Contexto:** quien ya paga una suscripción no quiere pagar además por uso. Se pidió poder entrar con
  la de ChatGPT (Codex) y con la de Claude.

## Qué está permitido (comprobado el 2026-12-27)

| Suscripción | Situación |
|---|---|
| ChatGPT Plus o Pro | OpenAI lo ofrece para aplicaciones de código abierto y locales: [documentación](https://developers.openai.com/siwc/token-sharing-open-source) |
| Claude Pro o Max | Anthropic [no permite](https://code.claude.com/docs/en/legal-and-compliance) que otra aplicación ofrezca su inicio de sesión ni use los planes de sus usuarios, salvo aprobación previa |

Con Claude queda lo que ya había: clave de API en el chat, o el Claude Code del usuario conectado por
MCP ([ADR-0017](0017-agentes-externos-por-mcp.md)). El formulario de Anthropic lleva hasta ahí.

## Decisión

1. **Es un proveedor más** del catálogo, con su protocolo (`Protocol::ChatGpt`). Cómo se entra está en
   `agent_chat::session`; cómo se le habla, en `responses`. Si otro servicio permite algo parecido, lo
   nuevo es solo la sesión.
2. **OAuth con PKCE** en el navegador del sistema y vuelta por `127.0.0.1`, sin secreto propio. Se
   comprueban el `state`, la firma del `id_token`, para quién es, su `nonce` y que dé permiso para usar
   el plan. Lo que llegue sin nuestro `state` se ignora y se sigue esperando.
3. **Las direcciones están en el código**, no en las preferencias: un archivo tocado no puede llevarse
   el permiso a otro sitio. Un «ChatGPT» que no sea el del catálogo se descarta.
4. **Se guarda lo justo** en el almacén de credenciales: el identificador del equipo (al azar), el de
   alta, el correo y el permiso para renovar. El de acceso, que dura una hora, solo en memoria. OpenAI
   propone un archivo; aquí las credenciales no van a archivos (ADR-0018).
5. **Renovar no se cancela.** El permiso para renovar vale una vez: si detener la respuesta cortara la
   renovación, se perdería el nuevo. Va en su propia tarea, y un bloqueo evita que dos ventanas de la
   aplicación lo usen a la vez.
6. **Solo un permiso muerto cierra la sesión.** Sin red o con OpenAI saturado, se conserva.
7. **Al llegar al límite no se pasa a otro proveedor.** Se dice y se enlaza la página de uso.
8. **Una cuenta a la vez.** «Usar otra cuenta» da de alta la nueva y cierra la anterior al terminar.

## Consecuencias

- El límite de cinco horas del plan Plus se comparte con las demás aplicaciones del usuario.
- La vía es para código abierto y local. Una versión de pago o alojada necesita [pedirlo
  aparte](https://openai.com/form/sign-in-with-chatgpt-interest/).
- Windows guarda como mucho 1280 letras por credencial: lo más largo se parte en trozos.
- El botón no lleva el logotipo: hay que usar el oficial, y aún no se ha pedido.
- Pendiente: probarlo con una cuenta real. Las pruebas usan un OpenAI simulado.
