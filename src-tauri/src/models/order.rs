use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidOrderValue {
    kind: &'static str,
    value: String,
}

impl fmt::Display for InvalidOrderValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid {}: {}", self.kind, self.value)
    }
}

impl Error for InvalidOrderValue {}

macro_rules! string_enum {
    ($name:ident, $kind:literal, { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }
        }

        impl TryFrom<&str> for $name {
            type Error = InvalidOrderValue;

            fn try_from(value: &str) -> Result<Self, Self::Error> {
                match value {
                    $($value => Ok(Self::$variant),)+
                    _ => Err(InvalidOrderValue { kind: $kind, value: value.to_owned() }),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }
    };
}

string_enum!(OrderType, "order type", {
    DineIn => "dine_in",
    Takeaway => "takeaway",
});

string_enum!(OrderStatus, "order status", {
    Pending => "pending",
    Preparing => "preparing",
    Ready => "ready",
    Served => "served",
    Cancelled => "cancelled",
});

string_enum!(OrderItemStatus, "order item status", {
    Pending => "pending",
    Preparing => "preparing",
    Ready => "ready",
    Served => "served",
    Cancelled => "cancelled",
});

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub id: String,
    pub order_code: String,
    pub order_type: OrderType,
    pub dining_table_id: Option<String>,
    pub customer_name: Option<String>,
    pub status: OrderStatus,
    pub subtotal: i64,
    pub closed_at: Option<String>,
    pub close_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItem {
    pub id: String,
    pub order_id: String,
    pub product_id: String,
    pub product_name: String,
    pub unit_price: i64,
    pub qty: i64,
    pub line_total: i64,
    pub notes: Option<String>,
    pub status: OrderItemStatus,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderStatusHistory {
    pub id: String,
    pub order_id: String,
    pub from_status: Option<OrderStatus>,
    pub to_status: OrderStatus,
    pub reason: Option<String>,
    pub changed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItemStatusHistory {
    pub id: String,
    pub order_item_id: String,
    pub from_status: Option<OrderItemStatus>,
    pub to_status: OrderItemStatus,
    pub reason: Option<String>,
    pub changed_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewOrder {
    pub order_type: OrderType,
    pub dining_table_id: Option<String>,
    pub customer_name: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderListItem {
    pub order: Order,
    pub dining_table_label: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetail {
    pub order: Order,
    pub dining_table_label: Option<String>,
    pub items: Vec<OrderItem>,
    pub status_history: Vec<OrderStatusHistory>,
    pub item_status_history: Vec<OrderItemStatusHistory>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderPage {
    pub items: Vec<OrderListItem>,
    pub page: i64,
    pub limit: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KitchenQueueItem {
    pub order_item_id: String,
    pub order_id: String,
    pub order_code: String,
    pub order_type: OrderType,
    pub dining_table_label: Option<String>,
    pub customer_name: Option<String>,
    pub product_name: String,
    pub qty: i64,
    pub notes: Option<String>,
    pub status: OrderItemStatus,
    pub created_at: String,
    pub status_changed_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KitchenQueueStatusCount {
    pub status: OrderItemStatus,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KitchenQueuePage {
    pub items: Vec<KitchenQueueItem>,
    pub status_counts: Vec<KitchenQueueStatusCount>,
    pub page: i64,
    pub limit: i64,
    pub total: i64,
}
