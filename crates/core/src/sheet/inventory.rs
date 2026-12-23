use crate::Core;
use crate::models::character::{AddInventoryRequest, UpdateInventoryRequest};
use crate::models::compendium::Item;

impl Core {
    /// Returns whether the item at `index` was removed.
    pub fn remove_inventory_item(&mut self, index: usize) -> bool {
        let Some(character_id) = self.active_character.as_ref().map(|c| c.id) else {
            return false;
        };
        let Some(inventory_id) = self.char_inventory.get(index).map(|item| item.id) else {
            return false;
        };

        let rt = self.rt.clone();
        match rt.block_on(
            self.client
                .remove_inventory_item(character_id, inventory_id),
        ) {
            Ok(()) => {
                self.char_inventory.remove(index);
                self.status_msg = "Item removed".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to remove item: {e}");
                false
            }
        }
    }

    pub fn toggle_inventory_equipped(&mut self, index: usize) {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return,
        };

        let Some(item) = self.char_inventory.get(index) else {
            return;
        };
        let inventory_id = item.id;
        let new_equipped = !item.is_equipped;

        let req = UpdateInventoryRequest {
            is_equipped: Some(new_equipped),
            ..Default::default()
        };

        let rt = self.rt.clone();
        match rt.block_on(
            self.client
                .update_inventory_item(character_id, inventory_id, &req),
        ) {
            Ok(updated) => {
                self.char_inventory[index] = updated;
                self.status_msg = if new_equipped {
                    "Item equipped".to_string()
                } else {
                    "Item unequipped".to_string()
                };
            }
            Err(e) => {
                self.status_msg = format!("Failed to update item: {e}");
            }
        }
    }

    pub fn toggle_inventory_attuned(&mut self, index: usize) {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return,
        };

        let Some(item) = self.char_inventory.get(index) else {
            return;
        };
        let inventory_id = item.id;
        let new_attuned = !item.is_attuned;

        let req = UpdateInventoryRequest {
            is_attuned: Some(new_attuned),
            ..Default::default()
        };

        let rt = self.rt.clone();
        match rt.block_on(
            self.client
                .update_inventory_item(character_id, inventory_id, &req),
        ) {
            Ok(updated) => {
                self.char_inventory[index] = updated;
                self.status_msg = if new_attuned {
                    "Item attuned".to_string()
                } else {
                    "Item unattuned".to_string()
                };
            }
            Err(e) => {
                self.status_msg = format!("Failed to update item: {e}");
            }
        }
    }

    pub fn update_inventory_quantity(&mut self, index: usize, delta: i32) {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return,
        };

        let Some(item) = self.char_inventory.get(index) else {
            return;
        };
        let inventory_id = item.id;
        let new_qty = item.quantity + delta;
        if new_qty < 0 {
            return;
        }

        let req = UpdateInventoryRequest {
            quantity: Some(new_qty),
            ..Default::default()
        };

        let rt = self.rt.clone();
        match rt.block_on(
            self.client
                .update_inventory_item(character_id, inventory_id, &req),
        ) {
            Ok(updated) => {
                self.char_inventory[index] = updated;
                self.status_msg = format!("Quantity: {new_qty}");
            }
            Err(e) => {
                self.status_msg = format!("Failed to update quantity: {e}");
            }
        }
    }

    /// Returns whether the item was added.
    pub fn add_item(&mut self, item_id: i32) -> bool {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return false,
        };

        let req = AddInventoryRequest {
            item_id,
            quantity: Some(1),
            is_equipped: None,
            is_attuned: None,
            notes: None,
        };

        let rt = self.rt.clone();
        match rt.block_on(self.client.add_inventory_item(character_id, &req)) {
            Ok(inv_item) => {
                self.char_inventory.push(inv_item);
                self.status_msg = "Item added!".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to add item: {e}");
                false
            }
        }
    }

    pub fn filtered_items(&self, search: &str) -> Vec<&Item> {
        let search = search.to_lowercase();
        self.all_items
            .iter()
            .filter(|i| search.is_empty() || i.name.to_lowercase().contains(&search))
            .take(50)
            .collect()
    }
}
