-- Reversa de 0001_init.up.sql.
--
-- Orden de DROP: primero la tabla con las FKs salientes (crease_patterns),
-- luego las tablas referenciadas (generation_sessions, shapes). Los índices
-- y CHECK constraints se eliminan implícitamente con su tabla; no requieren
-- DROP explícito.

BEGIN;

DROP TABLE IF EXISTS crease_patterns;
DROP TABLE IF EXISTS generation_sessions;
DROP TABLE IF EXISTS shapes;

COMMIT;
