-- Canonical inventory ledger table. Keep 0002 immutable for existing installs.
ALTER TABLE stock_movements RENAME TO inventory_movements;
DROP INDEX idx_stock_movements_product_created;
CREATE INDEX idx_inventory_movements_product_created ON inventory_movements(product_id, created_at);

ALTER TABLE categories ADD COLUMN is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1));
-- SQLite rejects a non-constant ADD COLUMN default when categories already has rows.
-- Backfill existing categories from their original creation timestamp.
ALTER TABLE categories ADD COLUMN updated_at TEXT NOT NULL DEFAULT '';
UPDATE categories SET updated_at = created_at;
CREATE INDEX idx_categories_active_name ON categories(is_active, name);

CREATE TRIGGER categories_validate_insert BEFORE INSERT ON categories
WHEN length(trim(NEW.name)) = 0 OR NEW.is_active NOT IN (0, 1)
BEGIN SELECT RAISE(ABORT, 'invalid_category_values'); END;
CREATE TRIGGER categories_validate_update BEFORE UPDATE ON categories
WHEN length(trim(NEW.name)) = 0 OR NEW.is_active NOT IN (0, 1)
BEGIN SELECT RAISE(ABORT, 'invalid_category_values'); END;

CREATE TRIGGER products_validate_category_insert BEFORE INSERT ON products
WHEN NEW.category_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM categories WHERE id = NEW.category_id AND is_active = 1)
BEGIN SELECT RAISE(ABORT, 'inactive_or_missing_category'); END;
CREATE TRIGGER products_validate_category_update BEFORE UPDATE OF category_id ON products
WHEN NEW.category_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM categories WHERE id = NEW.category_id AND is_active = 1)
BEGIN SELECT RAISE(ABORT, 'inactive_or_missing_category'); END;

CREATE TRIGGER products_integer_bounds_insert BEFORE INSERT ON products
WHEN NEW.price > 9000000000000000 OR NEW.cost > 9000000000000000 OR NEW.stock > 9000000000000000
BEGIN SELECT RAISE(ABORT, 'product_value_out_of_range'); END;
CREATE TRIGGER products_integer_bounds_update BEFORE UPDATE ON products
WHEN NEW.price > 9000000000000000 OR NEW.cost > 9000000000000000 OR NEW.stock > 9000000000000000
BEGIN SELECT RAISE(ABORT, 'product_value_out_of_range'); END;

CREATE TRIGGER transactions_validate_update BEFORE UPDATE ON transactions
WHEN NEW.subtotal < 0 OR NEW.discount < 0 OR NEW.discount > NEW.subtotal OR NEW.total != NEW.subtotal - NEW.discount OR NEW.paid < NEW.total OR NEW.change_amount != NEW.paid - NEW.total
BEGIN SELECT RAISE(ABORT, 'invalid_transaction_values'); END;
CREATE TRIGGER transaction_items_validate_bounds_insert BEFORE INSERT ON transaction_items
WHEN NEW.price > 9000000000000000 OR NEW.qty > 9000000000000000 OR NEW.line_total > 9000000000000000 OR NEW.line_total != NEW.price * NEW.qty
BEGIN SELECT RAISE(ABORT, 'invalid_transaction_item_values'); END;

CREATE TRIGGER inventory_movements_apply_insert AFTER INSERT ON inventory_movements
BEGIN
  UPDATE products SET stock = stock + NEW.quantity_delta, updated_at = NEW.created_at
  WHERE id = NEW.product_id AND is_active = 1 AND stock + NEW.quantity_delta BETWEEN 0 AND 9000000000000000;
  SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'inventory_movement_rejected') END;
END;
CREATE TRIGGER inventory_movements_immutable_update BEFORE UPDATE ON inventory_movements
BEGIN SELECT RAISE(ABORT, 'inventory_movements_are_immutable'); END;
CREATE TRIGGER inventory_movements_immutable_delete BEFORE DELETE ON inventory_movements
BEGIN SELECT RAISE(ABORT, 'inventory_movements_are_immutable'); END;
