CREATE TABLE dining_tables (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL CHECK (length(trim(label)) BETWEEN 1 AND 80),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE UNIQUE INDEX idx_dining_tables_label_nocase
    ON dining_tables(trim(label) COLLATE NOCASE);
CREATE INDEX idx_dining_tables_active_label
    ON dining_tables(is_active, label COLLATE NOCASE);

CREATE TABLE orders (
    id TEXT PRIMARY KEY,
    order_code TEXT NOT NULL UNIQUE
        CHECK (
            length(order_code) BETWEEN 16 AND 32
            AND substr(order_code, 1, 4) = 'ORD-'
            AND substr(order_code, 5, 8) NOT GLOB '*[^0-9]*'
            AND substr(order_code, 13, 1) = '-'
            AND substr(order_code, 14) NOT GLOB '*[^0-9]*'
        ),
    order_type TEXT NOT NULL CHECK (order_type IN ('dine_in', 'takeaway')),
    dining_table_id TEXT REFERENCES dining_tables(id) ON DELETE RESTRICT,
    customer_name TEXT
        CHECK (customer_name IS NULL OR length(trim(customer_name)) BETWEEN 1 AND 120),
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'preparing', 'ready', 'served', 'cancelled')),
    subtotal INTEGER NOT NULL DEFAULT 0 CHECK (subtotal BETWEEN 0 AND 9000000000000000),
    closed_at TEXT,
    close_reason TEXT
        CHECK (close_reason IS NULL OR length(trim(close_reason)) BETWEEN 1 AND 200),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK (
        (order_type = 'dine_in' AND dining_table_id IS NOT NULL)
        OR (order_type = 'takeaway' AND dining_table_id IS NULL)
    )
);

CREATE INDEX idx_orders_status_created
    ON orders(status, created_at DESC, id);
CREATE INDEX idx_orders_table_status
    ON orders(dining_table_id, status, closed_at);
CREATE UNIQUE INDEX idx_orders_one_open_per_table
    ON orders(dining_table_id)
    WHERE order_type = 'dine_in'
      AND dining_table_id IS NOT NULL
      AND status <> 'cancelled'
      AND closed_at IS NULL;

CREATE TABLE order_items (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    product_id TEXT NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    product_name TEXT NOT NULL CHECK (length(trim(product_name)) BETWEEN 1 AND 200),
    unit_price INTEGER NOT NULL CHECK (unit_price BETWEEN 0 AND 9000000000000000),
    qty INTEGER NOT NULL CHECK (qty BETWEEN 1 AND 999),
    line_total INTEGER NOT NULL
        CHECK (line_total BETWEEN 0 AND 9000000000000000)
        CHECK (line_total = unit_price * qty),
    notes TEXT CHECK (notes IS NULL OR length(trim(notes)) BETWEEN 1 AND 500),
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'preparing', 'ready', 'served', 'cancelled')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_order_items_order_created
    ON order_items(order_id, created_at, id);
CREATE INDEX idx_order_items_order_status
    ON order_items(order_id, status);
CREATE INDEX idx_order_items_product
    ON order_items(product_id);

CREATE TABLE order_status_history (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    from_status TEXT CHECK (
        from_status IS NULL OR from_status IN ('pending', 'preparing', 'ready', 'served', 'cancelled')
    ),
    to_status TEXT NOT NULL
        CHECK (to_status IN ('pending', 'preparing', 'ready', 'served', 'cancelled')),
    reason TEXT CHECK (reason IS NULL OR length(trim(reason)) BETWEEN 1 AND 200),
    changed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_order_status_history_order_changed
    ON order_status_history(order_id, changed_at, id);

CREATE TRIGGER order_status_history_immutable_update
BEFORE UPDATE ON order_status_history
BEGIN
    SELECT RAISE(ABORT, 'order_status_history_is_immutable');
END;
CREATE TRIGGER order_status_history_immutable_delete
BEFORE DELETE ON order_status_history
BEGIN
    SELECT RAISE(ABORT, 'order_status_history_is_immutable');
END;

CREATE TABLE order_item_status_history (
    id TEXT PRIMARY KEY,
    order_item_id TEXT NOT NULL REFERENCES order_items(id) ON DELETE RESTRICT,
    from_status TEXT CHECK (
        from_status IS NULL OR from_status IN ('pending', 'preparing', 'ready', 'served', 'cancelled')
    ),
    to_status TEXT NOT NULL
        CHECK (to_status IN ('pending', 'preparing', 'ready', 'served', 'cancelled')),
    reason TEXT CHECK (reason IS NULL OR length(trim(reason)) BETWEEN 1 AND 200),
    changed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_order_item_status_history_item_changed
    ON order_item_status_history(order_item_id, changed_at, id);

CREATE TRIGGER order_item_status_history_immutable_update
BEFORE UPDATE ON order_item_status_history
BEGIN
    SELECT RAISE(ABORT, 'order_item_status_history_is_immutable');
END;
CREATE TRIGGER order_item_status_history_immutable_delete
BEFORE DELETE ON order_item_status_history
BEGIN
    SELECT RAISE(ABORT, 'order_item_status_history_is_immutable');
END;

CREATE TABLE order_sequences (
    business_date TEXT PRIMARY KEY
        CHECK (length(business_date) = 8 AND business_date NOT GLOB '*[^0-9]*'),
    last_number INTEGER NOT NULL CHECK (last_number > 0)
);
