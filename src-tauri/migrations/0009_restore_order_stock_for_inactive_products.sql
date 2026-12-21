DROP TRIGGER inventory_movements_apply_insert;

CREATE TRIGGER inventory_movements_apply_insert AFTER INSERT ON inventory_movements
BEGIN
 UPDATE products SET stock=stock+NEW.quantity_delta,updated_at=NEW.created_at
 WHERE id=NEW.product_id
   AND (is_active=1 OR NEW.movement_type='order_cancel_restore')
   AND stock=NEW.stock_before
   AND stock+NEW.quantity_delta=NEW.stock_after
   AND stock+NEW.quantity_delta BETWEEN 0 AND 9000000000000000;
 SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'inventory_movement_rejected') END;
END;
