-- Tambahkan constraint untuk database POS yang sudah berjalan.
-- Migrasi awal tetap dipertahankan agar instalasi existing dapat di-upgrade.

CREATE TRIGGER products_validate_insert
BEFORE INSERT ON products
WHEN NEW.stock < 0 OR NEW.is_active NOT IN (0, 1)
BEGIN
    SELECT RAISE(ABORT, 'invalid_product_values');
END;

CREATE TRIGGER products_validate_update
BEFORE UPDATE ON products
WHEN NEW.stock < 0 OR NEW.is_active NOT IN (0, 1)
BEGIN
    SELECT RAISE(ABORT, 'invalid_product_values');
END;

CREATE TRIGGER transactions_validate_insert
BEFORE INSERT ON transactions
WHEN NEW.subtotal < 0
  OR NEW.discount < 0
  OR NEW.discount > NEW.subtotal
  OR NEW.total != NEW.subtotal - NEW.discount
  OR NEW.paid < NEW.total
  OR NEW.change_amount != NEW.paid - NEW.total
BEGIN
    SELECT RAISE(ABORT, 'invalid_transaction_values');
END;

CREATE TRIGGER transaction_items_validate_insert
BEFORE INSERT ON transaction_items
WHEN NEW.price < 0 OR NEW.line_total != NEW.price * NEW.qty
BEGIN
    SELECT RAISE(ABORT, 'invalid_transaction_item_values');
END;

CREATE INDEX idx_transaction_items_product ON transaction_items(product_id);

CREATE TABLE stock_movements (
    id TEXT PRIMARY KEY,
    product_id TEXT NOT NULL REFERENCES products(id),
    quantity_delta INTEGER NOT NULL CHECK (quantity_delta != 0),
    reason TEXT NOT NULL CHECK (length(trim(reason)) BETWEEN 1 AND 200),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX idx_stock_movements_product_created ON stock_movements(product_id, created_at);

CREATE TABLE invoice_sequences (
    business_date TEXT PRIMARY KEY,
    last_number INTEGER NOT NULL CHECK (last_number > 0)
);

CREATE TABLE transaction_sequence_lock (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    value INTEGER NOT NULL DEFAULT 0
);
INSERT INTO transaction_sequence_lock (id, value) VALUES (1, 0);

CREATE TRIGGER transaction_items_validate_update
BEFORE UPDATE ON transaction_items
WHEN NEW.price < 0 OR NEW.qty <= 0 OR NEW.line_total != NEW.price * NEW.qty
BEGIN SELECT RAISE(ABORT, 'invalid_transaction_item_values'); END;
