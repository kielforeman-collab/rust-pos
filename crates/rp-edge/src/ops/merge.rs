//! Merge customers / merge inventory (Wave 9 #12): thin Edge
//! wrappers over `rp_merge`, scoped to this edge's org/store.
//! The HTTP layer gates these Admin-only (`SystemAdmin`); the
//! actor recorded in `merge_log` + the audit trail is the
//! session user passed in by the handler, never a body field.

use rp_merge::{MergeOutcome, MergePreview};
use uuid::Uuid;

use crate::edge::Edge;
use crate::error::EdgeError;

impl Edge {
    pub async fn preview_customer_merge(
        &self,
        survivor_id: Uuid,
        duplicate_id: Uuid,
    ) -> Result<MergePreview, EdgeError> {
        Ok(rp_merge::preview_customer_merge(
            self.pool(),
            self.config().org_id,
            survivor_id,
            duplicate_id,
        )
        .await?)
    }

    pub async fn preview_product_merge(
        &self,
        survivor_id: Uuid,
        duplicate_id: Uuid,
    ) -> Result<MergePreview, EdgeError> {
        Ok(rp_merge::preview_product_merge(
            self.pool(),
            self.config().org_id,
            survivor_id,
            duplicate_id,
        )
        .await?)
    }

    pub async fn merge_customers(
        &self,
        actor_user_id: Uuid,
        survivor_id: Uuid,
        duplicate_id: Uuid,
    ) -> Result<MergeOutcome, EdgeError> {
        Ok(rp_merge::merge_customers(
            self.pool(),
            self.config().org_id,
            Some(self.config().store_id),
            actor_user_id,
            survivor_id,
            duplicate_id,
        )
        .await?)
    }

    pub async fn merge_products(
        &self,
        actor_user_id: Uuid,
        survivor_id: Uuid,
        duplicate_id: Uuid,
    ) -> Result<MergeOutcome, EdgeError> {
        Ok(rp_merge::merge_products(
            self.pool(),
            self.config().org_id,
            Some(self.config().store_id),
            actor_user_id,
            survivor_id,
            duplicate_id,
        )
        .await?)
    }
}
