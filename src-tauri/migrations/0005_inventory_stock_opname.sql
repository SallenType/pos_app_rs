ALTER TABLE inventory_movements ADD COLUMN physical_stock INTEGER
    CHECK (physical_stock IS NULL OR physical_stock BETWEEN 0 AND 9000000000000000);
CREATE TRIGGER inventory_movements_validate_opname_insert
BEFORE INSERT ON inventory_movements
WHEN (NEW.movement_type = 'stock_opname' AND
      (NEW.physical_stock IS NULL OR NEW.quantity_delta != NEW.physical_stock - NEW.stock_before))
  OR (NEW.movement_type != 'stock_opname' AND NEW.physical_stock IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'invalid_stock_opname_values');
END;
