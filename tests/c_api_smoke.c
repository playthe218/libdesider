#include <desider/desider.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0;

#define CHECK(cond)                                                           \
    do {                                                                      \
        if (!(cond)) {                                                        \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);  \
            failures++;                                                       \
        }                                                                     \
    } while (0)

int main(void)
{
    CHECK(desider_c_api_version() == 1);
    CHECK(desider_version() != NULL);
    CHECK(desider_last_error() != NULL);

    char *config = desider_config_dir();
    char *data = desider_data_dir();
    CHECK(config != NULL && strstr(config, "desider") != NULL);
    CHECK(data != NULL && strstr(data, "desider") != NULL);
    desider_string_free(config);
    desider_string_free(data);

    char *cleaned = desider_sessions_strip_desktop_codes("firefox %U");
    CHECK(cleaned != NULL && strcmp(cleaned, "firefox") == 0);
    desider_string_free(cleaned);

    DesiderUserList users = {0};
    CHECK(desider_users_list(&users) == 0);
    for (size_t i = 0; i < users.len; i++) {
        CHECK(users.users[i].name != NULL);
        CHECK(users.users[i].real_name != NULL);
    }
    desider_users_list_free(&users);

    DesiderDesktopSessionList sessions = {0};
    CHECK(desider_sessions_scan(&sessions) == 0);
    desider_sessions_list_free(&sessions);

    CHECK(desider_network_state() >= DESIDER_NETWORK_WIFI);
    CHECK(desider_network_state() <= DESIDER_NETWORK_UNKNOWN);

    DesiderBattery battery;
    int has_battery = desider_battery_read(&battery);
    CHECK(has_battery == 0 || has_battery == 1);
    if (has_battery) {
        CHECK(battery.percent <= 100);
    }

    CHECK(desider_auth_service() != NULL);
    CHECK(desider_auth_account_locked("root") >= -1);

    DesiderColorMap colors = {0};
    CHECK(desider_colors_load(&colors) == 0);
    CHECK(colors.len > 0);
    for (size_t i = 0; i < colors.len; i++) {
        CHECK(colors.entries[i].key != NULL);
        CHECK(colors.entries[i].value != NULL);
    }
    desider_colors_map_free(&colors);

    CHECK(desider_colors_save_one("accent", "#123456") == 0);
    colors = (DesiderColorMap){0};
    CHECK(desider_colors_load(&colors) == 0);
    int saw_accent = 0;
    for (size_t i = 0; i < colors.len; i++) {
        if (strcmp(colors.entries[i].key, "accent") == 0) {
            saw_accent = strcmp(colors.entries[i].value, "#123456") == 0;
        }
    }
    CHECK(saw_accent);
    desider_colors_map_free(&colors);
    CHECK(desider_colors_save_one("not_a_color_key", "#ffffff") == -1);

    CHECK(desider_users_list(NULL) == -1);
    CHECK(desider_last_error()[0] != '\0');
    desider_string_free(NULL);
    desider_tabbar_free(NULL);

    if (gtk_init_check()) {
        CHECK(desider_gtk_init() == 0);
        desider_theme_init();

        GtkApplication *app = gtk_application_new(
            "io.github.desider-project.DesiderCapiSmoke", G_APPLICATION_NON_UNIQUE);
        CHECK(app != NULL);
        GError *error = NULL;
        CHECK(g_application_register(G_APPLICATION(app), NULL, &error));
        g_clear_error(&error);

        GtkWidget *content = NULL;
        GtkApplicationWindow *window =
            desider_make_window(app, "C API Smoke", &content);
        CHECK(window != NULL && content != NULL);
        if (window) {
            desider_set_minimize_enabled(window, 0);
            desider_set_maximize_enabled(window, 0);
            desider_set_topbar_title_visible(window, 0);
            desider_extend_content_under_topbar(window);
            GtkWidget *topbar_widget = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
            desider_set_topbar_start(window, topbar_widget);
            g_object_unref(window);
        }

        GtkWidget *sidebar = NULL;
        GtkWidget *sidebar_content = NULL;
        GtkApplicationWindow *sidebar_window = desider_make_sidebar_window(
            app, "Sidebar Smoke", &sidebar, &sidebar_content);
        CHECK(sidebar_window != NULL && sidebar != NULL &&
              sidebar_content != NULL);
        if (sidebar_window) {
            g_object_unref(sidebar_window);
        }
        g_object_unref(app);

        DesiderTabBar *tabbar = desider_tabbar_new();
        CHECK(tabbar != NULL);
        if (tabbar) {
            CHECK(desider_tabbar_widget(tabbar) != NULL);
            CHECK(desider_tabbar_tab_count(tabbar) == 0);
            uint64_t id = desider_tabbar_add_tab(tabbar, "first");
            CHECK(id != 0);
            CHECK(desider_tabbar_tab_count(tabbar) == 1);
            desider_tabbar_set_active(tabbar, id, 1);
            CHECK(desider_tabbar_active(tabbar) == id);
            desider_tabbar_remove_tab(tabbar, id);
            CHECK(desider_tabbar_tab_count(tabbar) == 0);
            desider_tabbar_free(tabbar);
        }

        DesiderSidebarRow *row =
            desider_sidebar_row_new("preferences-system-symbolic", "Row");
        CHECK(row != NULL);
        if (row) {
            CHECK(desider_sidebar_row_widget(row) != NULL);
            desider_sidebar_row_set_selected(row, 1);
            CHECK(desider_sidebar_row_is_selected(row) == 1);
            desider_sidebar_row_free(row);
        }

        DesiderSwitch *toggle = desider_switch_new();
        CHECK(toggle != NULL);
        if (toggle) {
            CHECK(desider_switch_widget(toggle) != NULL);
            desider_switch_set_active(toggle, 1);
            CHECK(desider_switch_is_active(toggle) == 1);
            desider_switch_free(toggle);
        }

        DesiderCheckbox *checkbox = desider_checkbox_new();
        CHECK(checkbox != NULL);
        if (checkbox) {
            CHECK(desider_checkbox_widget(checkbox) != NULL);
            desider_checkbox_set_active(checkbox, 1);
            CHECK(desider_checkbox_is_active(checkbox) == 1);
            desider_checkbox_set_active(checkbox, 0);
            CHECK(desider_checkbox_is_active(checkbox) == 0);
            desider_checkbox_free(checkbox);
        }

        DesiderSlider *slider = desider_slider_new();
        CHECK(slider != NULL);
        if (slider) {
            CHECK(desider_slider_widget(slider) != NULL);
            desider_slider_set_range(slider, 0.0, 10.0);
            desider_slider_set_value(slider, 5.0);
            CHECK(desider_slider_value(slider) == 5.0);
            // A degenerate or reversed range must not produce NaN; the
            // current value is clamped into the effective range.
            desider_slider_set_range(slider, 5.0, 5.0);
            desider_slider_set_value(slider, 99.0);
            CHECK(desider_slider_value(slider) == 5.0);
            desider_slider_set_range(slider, 10.0, 0.0);
            desider_slider_set_value(slider, 5.0);
            CHECK(desider_slider_value(slider) == 5.0);
            desider_slider_free(slider);
        }

        DesiderSpinner *spinner = desider_spinner_new("Loading");
        CHECK(spinner != NULL);
        if (spinner) {
            CHECK(desider_spinner_widget(spinner) != NULL);
            desider_spinner_free(spinner);
        }

        DesiderConfirmDialog *dialog = desider_confirm_dialog_new();
        CHECK(dialog != NULL);
        if (dialog) {
            CHECK(desider_confirm_dialog_widget(dialog) != NULL);
            desider_confirm_dialog_set_text(dialog, "Continue?");
            desider_confirm_dialog_set_cancel_label(dialog, "Cancel");
            desider_confirm_dialog_set_confirm_label(dialog, "OK");
            desider_confirm_dialog_set_confirm_danger(dialog, 1);
            desider_confirm_dialog_set_cancel_visible(dialog, 1);
            desider_confirm_dialog_set_confirm_visible(dialog, 1);
            GtkWidget *extra = gtk_label_new("extra");
            desider_confirm_dialog_set_content(dialog, extra);
            desider_confirm_dialog_show(dialog, "Continue?");
            CHECK(desider_confirm_dialog_is_open(dialog) >= 0);
            desider_confirm_dialog_cancel(dialog);
            desider_confirm_dialog_hide(dialog);
            desider_confirm_dialog_free(dialog);
        }

        GtkRevealer *revealer = GTK_REVEALER(gtk_revealer_new());
        g_object_ref_sink(revealer);
        desider_dialog_show_modal(revealer);
        desider_dialog_hide_modal(revealer);
        desider_dialog_conceal_when_hidden(revealer);
        g_object_unref(revealer);

        DesiderUser synthetic = {
            .uid = 65534,
            .name = "nobody",
            .real_name = "Nobody",
            .icon = NULL,
            .locked = 0,
        };
        GtkWidget *avatar =
            desider_avatar_widget(&synthetic, 48, "av-smoke");
        CHECK(avatar != NULL);
        if (avatar) {
            g_object_unref(avatar);
        }
        GtkWidget *avatar_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        g_object_ref_sink(avatar_box);
        desider_avatar_fill(GTK_BOX(avatar_box), &synthetic);
        g_object_unref(avatar_box);

        static const unsigned char pixel_png[] = {
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
            0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
            0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
            0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41,
            0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
            0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99,
            0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
            0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        };
        GBytes *bytes =
            g_bytes_new_static(pixel_png, sizeof(pixel_png));
        GdkTexture *texture = gdk_texture_new_from_bytes(bytes, NULL);
        g_bytes_unref(bytes);
        CHECK(texture != NULL);
        if (texture) {
            GtkWidget *circle = desider_avatar_circle_new(texture);
            CHECK(circle != NULL);
            if (circle) {
                g_object_unref(circle);
            }
            DesiderBlurredBackdrop *backdrop = desider_blurred_backdrop_new();
            CHECK(backdrop != NULL);
            if (backdrop) {
                CHECK(desider_blurred_backdrop_widget(backdrop) != NULL);
                desider_blurred_backdrop_set_texture(backdrop, texture);
                CHECK(desider_blurred_backdrop_bake_blur(backdrop, NULL) == 0);
                desider_blurred_backdrop_free(backdrop);
            }
            g_object_unref(texture);
        }
    }

    if (failures) {
        fprintf(stderr, "%d C API test(s) failed\n", failures);
        return 1;
    }
    printf("C API smoke test passed\n");
    return 0;
}
