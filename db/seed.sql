-- Datos semilla: las dos shapes predefinidas del MVP (docs/plan.md).
-- Idempotente: puede ejecutarse repetidamente sin duplicar filas.

INSERT INTO shapes (name, display_name, kind, description)
VALUES
    (
        'dome',
        'Domo',
        'dome',
        'Aproximación de domo de baja complejidad poligonal, generada por la '
        'gramática "principle of three units" (docs/grammar-three-units.md) '
        'y validada rígidamente contra Kawasaki/Maekawa/rigid-foldability/colisiones.'
    ),
    (
        'bridge',
        'Puente',
        'bridge',
        'Aproximación de puente de baja complejidad poligonal, generada por la '
        'gramática "principle of three units" (docs/grammar-three-units.md) '
        'y validada rígidamente contra Kawasaki/Maekawa/rigid-foldability/colisiones.'
    )
ON CONFLICT (name) DO NOTHING;
