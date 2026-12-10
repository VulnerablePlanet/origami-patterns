# pdf-export Specification

## Purpose

Codificación del texto en el PDF exportado (WinAnsi/Latin-1).

## Requirements

### Requirement: texto en bytes Latin-1

El texto del PDF MUST escribirse como bytes WinAnsi sin pasar por UTF-8; un carácter 0x80–0xFF MUST salir como su byte y MUST NOT aparecer U+FFFD (`EF BF BD`). [P]

#### Scenario: punto medio
- GIVEN un pie con «·»
- WHEN se exporta
- THEN el PDF contiene el byte `0xB7` y no la secuencia `EF BF BD`

#### Scenario: letras acentuadas
- GIVEN el texto «montaña» y «página»
- WHEN se exporta
- THEN contiene los bytes `0xF1` y `0xE1`

#### Scenario: ASCII intacto
- GIVEN un pie solo ASCII
- WHEN se exporta
- THEN el flujo contiene el mismo texto que antes
