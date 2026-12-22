-- FASE 4.1: Migrasi additive untuk pengaturan toko, diskon master,
-- kolom transaksi/pembayaran, relasi item order, dan referensi transaksi pada movement sale.
-- Tidak mengubah migrasi 0001-0009 dan tidak me-rebuild tabel transactions/transaction_items/inventory_movements.

CREATE TABLE store_settings (
    id                  INTEGER PRIMARY KEY CHECK (id = 1),
    store_name          TEXT NOT NULL DEFAULT '',
    address             TEXT,
    phone               TEXT,
    tax_rate_bps        INTEGER NOT NULL DEFAULT 0 CHECK (tax_rate_bps BETWEEN 0 AND 10000),
    service_rate_bps    INTEGER NOT NULL DEFAULT 0 CHECK (service_rate_bps BETWEEN 0 AND 10000),
    paper_width_mm      INTEGER CHECK (paper_width_mm IS NULL OR paper_width_mm IN (58, 80)),
    characters_per_line INTEGER CHECK (characters_per_line IS NULL OR characters_per_line BETWEEN 16 AND 80),
    receipt_footer      TEXT,
    is_configured       INTEGER NOT NULL DEFAULT 0 CHECK (is_configured IN (0, 1)),
    updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO store_settings (id, store_name, tax_rate_bps, service_rate_bps, is_configured)
VALUES (1, '', 0, 0, 0);

CREATE TABLE discounts (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 100),
    discount_type TEXT NOT NULL CHECK (discount_type IN ('fixed', 'percent')),
    value         INTEGER NOT NULL CHECK (
        (discount_type = 'fixed' AND value BETWEEN 0 AND 9000000000000000)
        OR (discount_type = 'percent' AND value BETWEEN 0 AND 10000)
    ),
    is_active     INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    valid_from    TEXT,
    valid_until   TEXT,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK (valid_from IS NULL OR valid_until IS NULL OR valid_from <= valid_until)
);

CREATE INDEX idx_discounts_active_period_name
    ON discounts(is_active, valid_from, valid_until, name);

CREATE TRIGGER discounts_prevent_delete
BEFORE DELETE ON discounts
BEGIN
    SELECT RAISE(ABORT, 'discounts_cannot_be_deleted');
END;

ALTER TABLE transactions
    ADD COLUMN source TEXT NOT NULL DEFAULT 'standalone' CHECK (source IN ('standalone', 'order'));
ALTER TABLE transactions
    ADD COLUMN order_id TEXT REFERENCES orders(id) ON DELETE RESTRICT;
ALTER TABLE transactions
    ADD COLUMN discount_id TEXT REFERENCES discounts(id) ON DELETE SET NULL;
ALTER TABLE transactions
    ADD COLUMN discount_name_snapshot TEXT;
ALTER TABLE transactions
    ADD COLUMN discount_type_snapshot TEXT CHECK (
        discount_type_snapshot IS NULL OR discount_type_snapshot IN ('fixed', 'percent')
    );
ALTER TABLE transactions
    ADD COLUMN discount_value_snapshot INTEGER CHECK (
        discount_value_snapshot IS NULL OR discount_value_snapshot >= 0
    );
ALTER TABLE transactions
    ADD COLUMN service_rate_bps INTEGER NOT NULL DEFAULT 0 CHECK (service_rate_bps BETWEEN 0 AND 10000);
ALTER TABLE transactions
    ADD COLUMN service_charge INTEGER NOT NULL DEFAULT 0 CHECK (service_charge BETWEEN 0 AND 9000000000000000);
ALTER TABLE transactions
    ADD COLUMN tax_rate_bps INTEGER NOT NULL DEFAULT 0 CHECK (tax_rate_bps BETWEEN 0 AND 10000);
ALTER TABLE transactions
    ADD COLUMN tax_amount INTEGER NOT NULL DEFAULT 0 CHECK (tax_amount BETWEEN 0 AND 9000000000000000);
ALTER TABLE transactions
    ADD COLUMN receipt_snapshot_json TEXT;
ALTER TABLE transactions
    ADD COLUMN receipt_text TEXT;
ALTER TABLE transactions
    ADD COLUMN actor_label TEXT;

CREATE UNIQUE INDEX idx_transactions_order_id
    ON transactions(order_id)
    WHERE order_id IS NOT NULL;
CREATE INDEX idx_transactions_created_invoice
    ON transactions(created_at, invoice_no);

ALTER TABLE transaction_items
    ADD COLUMN order_item_id TEXT REFERENCES order_items(id) ON DELETE RESTRICT;

CREATE UNIQUE INDEX idx_transaction_items_order_item_id
    ON transaction_items(order_item_id)
    WHERE order_item_id IS NOT NULL;

ALTER TABLE inventory_movements
    ADD COLUMN transaction_id TEXT REFERENCES transactions(id) ON DELETE RESTRICT;

CREATE INDEX idx_inventory_movements_transaction_id
    ON inventory_movements(transaction_id);

DROP TRIGGER IF EXISTS transactions_validate_insert;
CREATE TRIGGER transactions_validate_insert
BEFORE INSERT ON transactions
WHEN NOT (
    (NEW.source = 'standalone' AND NEW.order_id IS NULL)
    OR (NEW.source = 'order' AND NEW.order_id IS NOT NULL)
)
  OR NEW.payment_method NOT IN ('cash', 'qris', 'transfer', 'card')
  OR NEW.subtotal < 0 OR NEW.subtotal > 9000000000000000
  OR NEW.discount < 0 OR NEW.discount > NEW.subtotal
  OR NEW.service_rate_bps < 0 OR NEW.service_rate_bps > 10000
  OR NEW.service_charge < 0 OR NEW.service_charge > 9000000000000000
  OR NEW.tax_rate_bps < 0 OR NEW.tax_rate_bps > 10000
  OR NEW.tax_amount < 0 OR NEW.tax_amount > 9000000000000000
  OR NEW.total < 0 OR NEW.total > 9000000000000000
  OR NEW.paid < 0 OR NEW.paid > 9000000000000000
  OR NEW.change_amount < 0 OR NEW.change_amount > 9000000000000000
  OR NEW.total != NEW.subtotal - NEW.discount + NEW.service_charge + NEW.tax_amount
  OR NEW.paid < NEW.total
  OR NEW.change_amount != NEW.paid - NEW.total
  OR (NEW.source = 'order' AND NEW.payment_method != 'cash' AND (NEW.paid != NEW.total OR NEW.change_amount != 0))
  OR (NEW.discount_type_snapshot IS NULL AND NEW.discount_value_snapshot IS NOT NULL)
  OR (NEW.discount_type_snapshot = 'fixed' AND (NEW.discount_value_snapshot IS NULL OR NEW.discount_value_snapshot < 0 OR NEW.discount_value_snapshot > 9000000000000000))
  OR (NEW.discount_type_snapshot = 'percent' AND (NEW.discount_value_snapshot IS NULL OR NEW.discount_value_snapshot < 0 OR NEW.discount_value_snapshot > 10000))
BEGIN
    SELECT RAISE(ABORT, 'invalid_transaction_values');
END;

DROP TRIGGER IF EXISTS transactions_validate_update;
CREATE TRIGGER transactions_validate_update
BEFORE UPDATE ON transactions
WHEN NOT (
    (NEW.source = 'standalone' AND NEW.order_id IS NULL)
    OR (NEW.source = 'order' AND NEW.order_id IS NOT NULL)
)
  OR NEW.payment_method NOT IN ('cash', 'qris', 'transfer', 'card')
  OR NEW.subtotal < 0 OR NEW.subtotal > 9000000000000000
  OR NEW.discount < 0 OR NEW.discount > NEW.subtotal
  OR NEW.service_rate_bps < 0 OR NEW.service_rate_bps > 10000
  OR NEW.service_charge < 0 OR NEW.service_charge > 9000000000000000
  OR NEW.tax_rate_bps < 0 OR NEW.tax_rate_bps > 10000
  OR NEW.tax_amount < 0 OR NEW.tax_amount > 9000000000000000
  OR NEW.total < 0 OR NEW.total > 9000000000000000
  OR NEW.paid < 0 OR NEW.paid > 9000000000000000
  OR NEW.change_amount < 0 OR NEW.change_amount > 9000000000000000
  OR NEW.total != NEW.subtotal - NEW.discount + NEW.service_charge + NEW.tax_amount
  OR NEW.paid < NEW.total
  OR NEW.change_amount != NEW.paid - NEW.total
  OR (NEW.source = 'order' AND NEW.payment_method != 'cash' AND (NEW.paid != NEW.total OR NEW.change_amount != 0))
  OR (NEW.discount_type_snapshot IS NULL AND NEW.discount_value_snapshot IS NOT NULL)
  OR (NEW.discount_type_snapshot = 'fixed' AND (NEW.discount_value_snapshot IS NULL OR NEW.discount_value_snapshot < 0 OR NEW.discount_value_snapshot > 9000000000000000))
  OR (NEW.discount_type_snapshot = 'percent' AND (NEW.discount_value_snapshot IS NULL OR NEW.discount_value_snapshot < 0 OR NEW.discount_value_snapshot > 10000))
BEGIN
    SELECT RAISE(ABORT, 'invalid_transaction_values');
END;

DROP TRIGGER IF EXISTS inventory_movements_validate_sale_insert;
CREATE TRIGGER inventory_movements_validate_sale_insert
BEFORE INSERT ON inventory_movements
WHEN (NEW.movement_type = 'sale' AND (
        NEW.transaction_id IS NULL
        OR NOT EXISTS (
            SELECT 1 FROM transactions
            WHERE id = NEW.transaction_id AND source = 'standalone'
        )
     ))
  OR (NEW.movement_type != 'sale' AND NEW.transaction_id IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'invalid_sale_transaction_reference');
END;
