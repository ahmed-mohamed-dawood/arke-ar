# Atheer — the failing tests on 974d71a8 (run 53157998899, job 164611946527)

Source: the job's own summary step ("failing tests", every `FAIL [` line of nextest.log), read from
https://github.com/ahmed-mohamed-dawood/atheer/actions/runs/53157998899/job/164611946527

Summary line: `Summary [ 573.425s] 5961 tests run: 5847 passed (8 slow), 114 failed, 94 skipped`

## Counts

| crate | unique names | failed all 4 attempts | recovered on retry |
| --- | --- | --- | --- |
| atheer-app | 110 | 101 | 9 |
| atheer-core | 2 | 0 | 2 |
| atheer-platform | 1 | 0 | 1 |
| atheer-ui | 1 | 0 | 1 |
| **total** | **114** | **101** | **13** |

## Deterministic: failed all four attempts (101)

```
atheer-app tests::a11y_tree::accent_swatches_and_custom
atheer-app tests::a11y_tree::arrows_change_a_closed_dropdown
atheer-app tests::a11y_tree::every_control_is_named
atheer-app tests::a11y_tree::settings_work_from_the_keyboard
atheer-app tests::a11y_tree::tab_brings_a_text_field_into_view
atheer-app tests::a11y_tree::tab_brings_the_control_into_view
atheer-app tests::a11y_tree::tab_reaches_every_settings_control
atheer-app tests::a11y_tree::tab_stays_in_the_remove_dialog
atheer-app tests::a11y_tree::the_welcome_page_takes_the_focus_and_gives_it_back
atheer-app tests::a11y_tree::whats_new_links_work_from_the_keyboard
atheer-app tests::arrange::shift_alt_moves_a_sidebar_section_and_says_where
atheer-app tests::basit_page::a_move_with_no_destination_waits_for_the_answer
atheer-app tests::basit_page::a_rename_names_the_file_and_the_name
atheer-app tests::basit_page::a_rename_replaces_the_whole_name
atheer-app tests::confirm_keys::enter_confirms_while_shift_is_held
atheer-app tests::confirm_keys::it_opens_on_the_confirm_button_and_space_confirms
atheer-app tests::confirm_keys::left_after_right_goes_back_to_confirm
atheer-app tests::confirm_keys::y_and_n_answer_with_shift_still_down
atheer-app tests::confirm_keys::y_confirms_on_the_cancel_button
atheer-app tests::conflicts::own_folder_copies_keep_both_and_moves_do_nothing
atheer-app tests::context_menu::context_menu_items_selection_and_keyboard
atheer-app tests::context_menu::each_files_menu_is_as_built_with_the_layout_stored
atheer-app tests::dialog_keys::enter_still_confirms_on_the_press
atheer-app tests::dialog_keys::space_confirms_the_permanent_delete_on_release
atheer-app tests::dialog_keys::the_dialog_over_a_rename_owns_enter_and_escape
atheer-app tests::dialog_keys::the_dialog_over_a_rename_owns_space
atheer-app tests::dialog_keys::y_confirms_and_n_cancels_the_permanent_delete
atheer-app tests::edit_layout::an_empty_sidebar_goes_and_comes_back_to_edit
atheer-app tests::file_ops::delete_recycles_and_selects_next
atheer-app tests::keyboard_reach::changed_settings::remove_atheer_by_keyboard
atheer-app tests::keyboard_reach::every_surface_has_a_test
atheer-app tests::keyboard_reach::every_surface_is_listed
atheer-app tests::keyboard_reach::remove_atheer_by_keyboard
atheer-app tests::listing::opened_files_carry_the_view_sort
atheer-app tests::menu_customize::a_pinned_command_is_drawn_where_the_layout_puts_it
atheer-app tests::menu_customize::the_menu_follows_the_order_set_in_settings
atheer-app tests::menu_parts::pinned_rows_that_are_gone_keep_their_places
atheer-app tests::place_menus::a_row_looks_the_same_everywhere
atheer-app tests::place_menus::the_layout_of_a_menu_as_built_changes_nothing
atheer-app tests::popup_menus::a_press_on_a_menus_shadow_acts_on_what_is_below
atheer-app tests::popup_menus::a_settings_dropdown_closes_on_a_press_beside_it
atheer-app tests::popup_menus::a_settings_dropdown_opened_with_the_mouse_shows_no_keyboard_cursor
atheer-app tests::popup_menus::icon_buttons_have_room_for_their_labels
atheer-app tests::popup_menus::icon_buttons_keep_their_letter_in_the_label
atheer-app tests::popup_menus::shift_click_on_the_menus_delete_button_asks_to_delete_permanently
atheer-app tests::preview_info::a_short_window_keeps_the_details_on_screen
atheer-app tests::preview_info::wide_preview_pane_keeps_the_name_beside_the_actions
atheer-app tests::preview_select::the_details_fold_away_and_the_preview_takes_their_room
atheer-app tests::quiet_toasts::a_permanent_delete_shows_no_toast
atheer-app tests::quiet_update::an_installer_needing_approval_is_offered_as_administrator
atheer-app tests::quiet_update::switching_the_channel_drops_a_download_it_doesnt_offer
atheer-app tests::quiet_update::switching_the_channel_stops_a_download_it_doesnt_offer
atheer-app tests::quiet_update::the_card_goes_from_found_to_ready_without_the_available_step
atheer-app tests::quiet_update::the_settings_switch_checks_right_away
atheer-app tests::quiet_update::with_automatic_updates_off_the_card_offers_the_download
atheer-app tests::rtl_marquee::a_marquee_in_the_column_view_takes_a_row_with_no_levels_right_to_left
atheer-app tests::settings_page::settings_rows_keep_their_titles_in_a_narrow_window
atheer-app tests::settings_page::the_about_page_stands_his_picture_out_of_the_card
atheer-app tests::settings_page::the_license_line_stays_in_a_narrow_window
atheer-app tests::settings_page::the_licenses_page_carries_the_notice
atheer-app tests::settings_page::the_settings_file_is_shown_in_atheer
atheer-app tests::settings_page::the_wheel_over_the_report_scrolls_the_report_first
atheer-app tests::settings_page::uninstall_asks_before_removing
atheer-app tests::settings_search::a_category_ends_the_search
atheer-app tests::settings_search::arrows_pick_a_hit_and_a_click_goes_there
atheer-app tests::settings_search::enter_shows_the_page_and_lights_the_setting
atheer-app tests::settings_search::escape_clears_then_leaves
atheer-app tests::settings_search::every_page_is_searched
atheer-app tests::settings_search::the_drag_default_setting_is_found
atheer-app tests::settings_search::the_pages_are_listed_in_order
atheer-app tests::shelf_panel::copy_and_move_take_the_selected_items
atheer-app tests::sidebar_sections::the_headings_open_the_sections_menu_with_the_tabs_on_top
atheer-app tests::sidebar_tree::inside_a_favorite_the_sidebar_scrolls_to_the_folder
atheer-app tests::sidebar_tree::the_current_folder_is_scrolled_into_view
atheer-app tests::sides::a_narrow_window_shows_the_side_in_use
atheer-app tests::sides::a_tab_is_dragged_to_the_other_side
atheer-app tests::sides::the_tab_menu_puts_tabs_on_the_other_side
atheer-app tests::smart_folders::an_edited_query_of_its_own_replaces_only_that_row
atheer-app tests::source_checks::code_stays_in_its_layer
atheer-app tests::source_checks::controls_come_from_the_components
atheer-app tests::source_checks::drawn_globals_are_observed
atheer-app tests::source_checks::shared_state_is_listed
atheer-app tests::source_checks::ui_code_uses_theme_tokens
atheer-app tests::source_checks::ui_text_comes_from_locales
atheer-app tests::source_checks::window_refreshes_are_listed
atheer-app tests::title_bar_tabs::home_has_the_navigation_group_in_the_bar_too
atheer-app tests::title_bar_tabs::the_pages_search_under_the_title_row
atheer-app tests::title_bar_tabs::the_tabs_take_their_width_before_the_drag_area_does
atheer-app tests::top_bar::a_960_px_window_keeps_the_buttons_in_a_deep_folder
atheer-app tests::top_bar::a_folder_under_the_drive_keeps_its_name
atheer-app tests::top_bar::the_buttons_fold_by_the_width_alone
atheer-app tests::top_bar::the_pane_row_keeps_up_with_a_resize
atheer-app tests::top_bar::the_path_settles_in_the_frame_the_row_changes
atheer-app tests::whats_new::a_fix_release_only_shows_a_notice
atheer-app tests::whats_new::a_screen_reader_hears_the_update_state
atheer-app tests::whats_new::about_has_whats_new_in_its_own_card
atheer-app tests::whats_new::an_update_past_a_feature_release_shows_its_cards
atheer-app tests::whats_new::settings_about_shows_it_and_turns_it_off
atheer-app tests::whats_new::switching_the_channel_drops_the_old_answer
atheer-app tests::whats_new::update_notice_shows_the_notes_and_can_be_closed
atheer-app tests::workspace_foot::the_shelf_opens_over_the_row
```

## Flaky: failed an attempt, passed a later one (13)

```
atheer-app basit_reader::slot_tests::a_rename_names_the_file_and_the_name_on_a_real_disk
atheer-app basit_reader::slot_tests::an_answer_finishes_the_move_on_a_real_disk
atheer-app texts::tests::a_linux_wording_keeps_the_placeholders_of_its_key
atheer-app texts::tests::every_text_comes_out_as_written
atheer-app update::tests::swaps_in_the_program_of_a_release_tarball
atheer-app whats_new::tests::an_rc_carries_its_pending_changesets_in_the_ui_language
atheer-app workspace::settings_panel::registry::tests::pages_are_in_their_order
atheer-app workspace::settings_panel::registry::tests::rows_are_declared_in_the_order_drawn
atheer-app workspace::settings_panel::search::tests::the_english_text_matches_too
atheer-core empty_folders::tests::a_folder_holding_a_file_stays_and_so_does_what_holds_it
atheer-core empty_folders::tests::a_folder_of_empty_folders_is_empty_once_they_go
atheer-platform windows::topmost::tests::the_desktop_is_not_above_the_others
atheer-ui theme::tests::pure_black_stays_black
```
