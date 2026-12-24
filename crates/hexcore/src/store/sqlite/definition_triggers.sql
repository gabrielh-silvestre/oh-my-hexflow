CREATE TRIGGER IF NOT EXISTS records_rule_in_force BEFORE INSERT ON records
BEGIN
  SELECT RAISE(ABORT, 'superseded definition') WHERE NEW.def_hash <> (
    SELECT json_extract(body, '$.data.def_hash') FROM records
     WHERE tenant = NEW.tenant AND lineage_kind = 'node'
       AND lineage_key = CASE NEW.lineage_kind WHEN 'node' THEN 'type-definitions.' ELSE 'relation-definitions.' END || NEW.type
     ORDER BY seq DESC LIMIT 1);
END;
CREATE TRIGGER IF NOT EXISTS records_definition_kept BEFORE INSERT ON records
WHEN NEW.type = 'type-definition' AND NEW.retired = 1
BEGIN SELECT RAISE(ABORT, 'definitions are never retired'); END;
