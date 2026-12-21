ALTER TABLE products ADD COLUMN low_stock_threshold INTEGER NOT NULL DEFAULT 5 CHECK (low_stock_threshold BETWEEN 0 AND 9000000000000000);
ALTER TABLE inventory_movements ADD COLUMN movement_type TEXT NOT NULL DEFAULT 'stock_adjustment' CHECK (movement_type IN ('opening_stock','stock_in','stock_out','stock_adjustment','sale'));
ALTER TABLE inventory_movements ADD COLUMN stock_before INTEGER NOT NULL DEFAULT 0 CHECK (stock_before BETWEEN 0 AND 9000000000000000);
ALTER TABLE inventory_movements ADD COLUMN stock_after INTEGER NOT NULL DEFAULT 0 CHECK (stock_after BETWEEN 0 AND 9000000000000000);
DROP TRIGGER inventory_movements_apply_insert;
CREATE TRIGGER inventory_movements_apply_insert AFTER INSERT ON inventory_movements
BEGIN
 UPDATE products SET stock=stock+NEW.quantity_delta,updated_at=NEW.created_at WHERE id=NEW.product_id AND is_active=1 AND stock=NEW.stock_before AND stock+NEW.quantity_delta=NEW.stock_after AND stock+NEW.quantity_delta BETWEEN 0 AND 9000000000000000;
 SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'inventory_movement_rejected') END;
END;
CREATE TRIGGER transactions_integer_bounds_insert BEFORE INSERT ON transactions WHEN NEW.subtotal>9000000000000000 OR NEW.discount>9000000000000000 OR NEW.total>9000000000000000 OR NEW.paid>9000000000000000 OR NEW.change_amount>9000000000000000 BEGIN SELECT RAISE(ABORT,'transaction_value_out_of_range'); END;
CREATE TRIGGER transactions_integer_bounds_update BEFORE UPDATE ON transactions WHEN NEW.subtotal>9000000000000000 OR NEW.discount>9000000000000000 OR NEW.total>9000000000000000 OR NEW.paid>9000000000000000 OR NEW.change_amount>9000000000000000 BEGIN SELECT RAISE(ABORT,'transaction_value_out_of_range'); END;
