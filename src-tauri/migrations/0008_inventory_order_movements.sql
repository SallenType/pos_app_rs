-- No table references inventory_movements; rebuild keeps the ledger's existing rows immutable.
CREATE TABLE inventory_movements_rebuilt (
    id TEXT PRIMARY KEY,
    product_id TEXT NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    order_id TEXT REFERENCES orders(id) ON DELETE RESTRICT,
    order_item_id TEXT REFERENCES order_items(id) ON DELETE RESTRICT,
    quantity_delta INTEGER NOT NULL CHECK (quantity_delta != 0 OR movement_type = 'stock_opname'),
    reason TEXT NOT NULL CHECK (length(trim(reason)) BETWEEN 1 AND 200),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    movement_type TEXT NOT NULL DEFAULT 'stock_adjustment'
      CHECK (movement_type IN (
        'opening_stock', 'stock_in', 'stock_out', 'stock_adjustment', 'sale', 'stock_opname',
        'order_add', 'order_cancel_restore'
      )),
    stock_before INTEGER NOT NULL DEFAULT 0 CHECK (stock_before BETWEEN 0 AND 9000000000000000),
    stock_after INTEGER NOT NULL DEFAULT 0 CHECK (stock_after BETWEEN 0 AND 9000000000000000),
    physical_stock INTEGER CHECK (physical_stock IS NULL OR physical_stock BETWEEN 0 AND 9000000000000000),
    CHECK (
      (movement_type IN ('order_add', 'order_cancel_restore')
        AND order_id IS NOT NULL AND order_item_id IS NOT NULL)
      OR
      (movement_type NOT IN ('order_add', 'order_cancel_restore')
        AND order_id IS NULL AND order_item_id IS NULL)
    ),
    CHECK (movement_type != 'order_add' OR quantity_delta < 0),
    CHECK (movement_type != 'order_cancel_restore' OR quantity_delta > 0)
);

INSERT INTO inventory_movements_rebuilt (
    id, product_id, quantity_delta, reason, created_at, movement_type,
    stock_before, stock_after, physical_stock
)
SELECT
    id, product_id, quantity_delta, reason, created_at, movement_type,
    stock_before, stock_after, physical_stock
FROM inventory_movements;

DROP TABLE inventory_movements;
ALTER TABLE inventory_movements_rebuilt RENAME TO inventory_movements;

CREATE INDEX idx_inventory_movements_product_created
    ON inventory_movements(product_id, created_at);
CREATE INDEX idx_inventory_movements_order_id
    ON inventory_movements(order_id);
CREATE INDEX idx_inventory_movements_order_item_id
    ON inventory_movements(order_item_id);
CREATE UNIQUE INDEX idx_inventory_movements_order_cancel_restore_once
    ON inventory_movements(order_item_id)
    WHERE movement_type = 'order_cancel_restore';

CREATE TRIGGER inventory_movements_apply_insert AFTER INSERT ON inventory_movements
BEGIN
 UPDATE products SET stock=stock+NEW.quantity_delta,updated_at=NEW.created_at
 WHERE id=NEW.product_id AND is_active=1 AND stock=NEW.stock_before
   AND stock+NEW.quantity_delta=NEW.stock_after
   AND stock+NEW.quantity_delta BETWEEN 0 AND 9000000000000000;
 SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'inventory_movement_rejected') END;
END;

CREATE TRIGGER inventory_movements_validate_opname_insert
BEFORE INSERT ON inventory_movements
WHEN (NEW.movement_type='stock_opname' AND
      (NEW.physical_stock IS NULL OR NEW.quantity_delta != NEW.physical_stock-NEW.stock_before OR NEW.stock_after != NEW.physical_stock))
  OR (NEW.movement_type!='stock_opname' AND NEW.physical_stock IS NOT NULL)
BEGIN SELECT RAISE(ABORT,'invalid_stock_opname_values'); END;

CREATE TRIGGER inventory_movements_immutable_update BEFORE UPDATE ON inventory_movements
BEGIN SELECT RAISE(ABORT,'inventory_movements_are_immutable'); END;
CREATE TRIGGER inventory_movements_immutable_delete BEFORE DELETE ON inventory_movements
BEGIN SELECT RAISE(ABORT,'inventory_movements_are_immutable'); END;
