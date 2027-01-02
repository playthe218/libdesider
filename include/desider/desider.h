/*
 * libdesider C API (beta)
 *
 * Link with: pkg-config --cflags --libs desider
 *
 * Ownership rules:
 *   - Functions returning `char *` allocate a string; free it with
 *     desider_string_free().
 *   - Functions filling `*List` structs allocate their contents; free them
 *     with the matching `*_free()` function.
 *   - Strings are UTF-8. Nullable output strings are NULL when absent.
 *   - `GtkWidget *` results that are documented as borrowed stay valid while
 *     their owning window or handle is alive. Do not unref borrowed pointers.
 *   - Callbacks run on the GTK/GLib thread and must not throw C++ exceptions
 *     across the C ABI.
 *   - Unless noted otherwise, call GTK-related functions on the GTK main
 *     thread after gtk_init()/GtkApplication startup.
 */

#ifndef DESIDER_DESIDER_H
#define DESIDER_DESIDER_H

#include <stddef.h>
#include <stdint.h>
#include <cairo.h>
#include <gtk/gtk.h>

#ifdef __cplusplus
extern "C" {
#endif

#define DESIDER_C_API_VERSION 1
#define DESIDER_SQUIRCLE_K 0.667

/* Authentication result codes. */
enum {
    DESIDER_AUTH_OK = 0,
    DESIDER_AUTH_FAILED = 1,
    DESIDER_AUTH_ACCOUNT = 2,
    DESIDER_AUTH_SERVICE = 3,
    DESIDER_AUTH_INTERNAL = 4
};

/* Desktop session kinds. DESIDER_SESSION_X11 is kept for API compatibility,
 * but DDM only discovers and launches Wayland sessions; X11 applications are
 * expected to run through XWayland. */
enum {
    DESIDER_SESSION_WAYLAND = 0,
    DESIDER_SESSION_X11 = 1
};

/* Network states. */
enum {
    DESIDER_NETWORK_WIFI = 0,
    DESIDER_NETWORK_WIRED = 1,
    DESIDER_NETWORK_OFFLINE = 2,
    DESIDER_NETWORK_UNKNOWN = 3
};

/* ------------------------------------------------------------------------- */
/* Common helpers                                                            */
/* ------------------------------------------------------------------------- */

const char *desider_version(void);
uint32_t desider_c_api_version(void);

/* Error message for the last failed call on the current thread. The pointer
 * is owned by the library and valid until the next failing call on this
 * thread. */
const char *desider_last_error(void);

/* Frees a string returned by this library. NULL is accepted. */
void desider_string_free(char *string);

typedef struct DesiderStringList {
    char **strings;
    size_t len;
} DesiderStringList;

void desider_string_list_free(DesiderStringList *list);

typedef struct DesiderU32List {
    uint32_t *values;
    size_t len;
} DesiderU32List;

void desider_u32_list_free(DesiderU32List *list);

/* ------------------------------------------------------------------------- */
/* Config, colours, status, theme                                             */
/* ------------------------------------------------------------------------- */

/* Returned strings are newly allocated; free with desider_string_free(). */
char *desider_config_dir(void);
char *desider_data_dir(void);

typedef struct DesiderColorEntry {
    char *key;
    char *value;
} DesiderColorEntry;

typedef struct DesiderColorMap {
    DesiderColorEntry *entries;
    size_t len;
} DesiderColorMap;

/* Fills `out` with the effective colour map. Returns 0 on success. */
int desider_colors_load(DesiderColorMap *out);
void desider_colors_map_free(DesiderColorMap *map);

/* Save one or more key/value pairs. Returns 0 on success. */
int desider_colors_save(const char *const *keys,
                        const char *const *values,
                        size_t len);
int desider_colors_save_one(const char *key, const char *value);

/* Returns newly allocated CSS text; free with desider_string_free(). */
char *desider_colors_css_overrides(void);

typedef struct DesiderBattery {
    uint8_t percent;
    uint8_t charging;
    uint8_t plugged;
} DesiderBattery;

/* Returns 1 when a battery was found, 0 otherwise. */
int desider_battery_read(DesiderBattery *out);

/* Returns one of DESIDER_NETWORK_*. */
int desider_network_state(void);

/* Apply the Adwaita theme and the Desider stylesheet. */
void desider_theme_init(void);

/* Ensure GTK is initialized and adopted by the C API. Call after your own
 * gtk_init()/GtkApplication startup, or before UI calls if you have not
 * initialized GTK yourself. Returns 0 on success. */
int desider_gtk_init(void);

/* Append an Apple-style continuous rounded rectangle to a Cairo path. */
void desider_cairo_rounded_rect(cairo_t *cr,
                                double x, double y, double w, double h,
                                double r);

/* ------------------------------------------------------------------------- */
/* Users                                                                      */
/* ------------------------------------------------------------------------- */

typedef struct DesiderUser {
    uint32_t uid;
    char *name;
    char *real_name;
    char *icon;       /* NULL when no avatar file was found */
    uint8_t locked;
} DesiderUser;

typedef struct DesiderUserList {
    DesiderUser *users;
    size_t len;
} DesiderUserList;

/* Enumerate human accounts. Returns 0 on success. */
int desider_users_list(DesiderUserList *out);
void desider_users_list_free(DesiderUserList *list);

/* Query AccountsService lock state. Returns 1 when known (and stores the
 * result in `*locked`), 0 when AccountsService cannot answer. */
int desider_users_accounts_locked(const char *user, int *locked);

/* Best-effort avatar path. Returns NULL if none found. */
char *desider_users_avatar_path(const char *user);

typedef struct DesiderPasswdInfo {
    uint32_t uid;
    uint32_t gid;
    char *home;
    char *shell;
} DesiderPasswdInfo;

/* Look up a user through NSS. Returns 1 when found, 0 otherwise. */
int desider_passwd_info(const char *user, DesiderPasswdInfo *out);
void desider_passwd_info_free(DesiderPasswdInfo *info);

/* ------------------------------------------------------------------------- */
/* Authentication and sessions                                                */
/* ------------------------------------------------------------------------- */

int desider_auth_authenticate(const char *user, const char *password);
int desider_auth_authenticate_with(const char *service,
                                   const char *user,
                                   const char *password);
int desider_auth_authenticate_in_dir(const char *service,
                                     const char *user,
                                     const char *password,
                                     const char *confdir);

/* The PAM service chosen by libdesider. Returned pointer is static; do not
 * free. */
const char *desider_auth_service(void);

/* -1 = unknown, 0 = unlocked, 1 = locked. */
int desider_auth_account_locked(const char *user);
int desider_auth_faillock_locked(const char *user);

/* Returns 1 when locked (and writes remaining seconds), 0 when not locked
 * (or unknown). */
int desider_auth_faillock_status(const char *user, uint64_t *remaining_secs);

/* Permanently switch the current process credentials. Returns 0 on success.
 * This rejects uid/gid 0; use with care in multi-threaded programs. */
int desider_auth_switch_user(const char *user);

/* Opaque open PAM session. Freeing it closes the session and deletes
 * credentials. */
typedef struct DesiderPamSession DesiderPamSession;

/* Open a PAM session and optionally authenticate with `password`. On success
 * returns 0 and stores the new session and its environment list. */
int desider_pam_open_session(const char *service,
                             const char *user,
                             const char *tty,
                             DesiderPamSession **session_out,
                             DesiderStringList *env_out);
int desider_pam_open_session_with_password(const char *service,
                                           const char *user,
                                           const char *tty,
                                           const char *password,
                                           DesiderPamSession **session_out,
                                           DesiderStringList *env_out);
void desider_pam_session_free(DesiderPamSession *session);

/* ------------------------------------------------------------------------- */
/* Desktop session files                                                      */
/* ------------------------------------------------------------------------- */

typedef struct DesiderDesktopSession {
    char *id;
    char *name;
    char *exec;
    char *cleaned_exec;
    char *current_desktop;
    int kind; /* DESIDER_SESSION_* */
} DesiderDesktopSession;

typedef struct DesiderDesktopSessionList {
    DesiderDesktopSession *sessions;
    size_t len;
} DesiderDesktopSessionList;

/* Returns 0 on success. */
int desider_sessions_scan(DesiderDesktopSessionList *out);
void desider_sessions_list_free(DesiderDesktopSessionList *list);
void desider_desktop_session_free(DesiderDesktopSession *session);

/* Returns 1 when found, 0 when not found, -1 on invalid input. */
int desider_sessions_find_by_exec(const char *exec,
                                  DesiderDesktopSession *out);
int desider_sessions_parse_desktop(const char *id,
                                   int kind,
                                   const char *text,
                                   DesiderDesktopSession *out);

/* Returns a newly allocated cleaned command. */
char *desider_sessions_strip_desktop_codes(const char *exec);

/* Static strings for a session kind; do not free. NULL for invalid kind. */
const char *desider_sessions_xdg_type(int kind);
const char *desider_sessions_pam_service(int kind);

/* ------------------------------------------------------------------------- */
/* systemd-logind                                                             */
/* ------------------------------------------------------------------------- */

typedef struct DesiderLogindSession {
    char *id;
    char *user;
    char *tty;
    uint32_t vt_nr;
    char *session_class;
    char *service;
} DesiderLogindSession;

typedef struct DesiderLogindSessionList {
    DesiderLogindSession *sessions;
    size_t len;
} DesiderLogindSessionList;

int desider_logind_list_sessions(DesiderLogindSessionList *out);
void desider_logind_session_list_free(DesiderLogindSessionList *list);
int desider_logind_used_vts(DesiderU32List *out);
int desider_logind_logged_in_users(DesiderStringList *out);

/* Returns 1 on success, 0 on failure. */
int desider_logind_activate(const char *session_id);

/* ------------------------------------------------------------------------- */
/* Windows and topbar                                                         */
/* ------------------------------------------------------------------------- */

/* Create a standard Desider window. The returned window is transfer-full
 * (unref it with g_object_unref when done). `content_out`, if non-NULL,
 * receives a borrowed content GtkBox valid while the window exists. */
GtkApplicationWindow *desider_make_window(GtkApplication *app,
                                          const char *title,
                                          GtkWidget **content_out);

/* Create the sidebar window variant. `sidebar_out` and `content_out` receive
 * borrowed GtkBox pointers valid while the window exists. */
GtkApplicationWindow *desider_make_sidebar_window(GtkApplication *app,
                                                  const char *title,
                                                  GtkWidget **sidebar_out,
                                                  GtkWidget **content_out);

void desider_extend_content_under_topbar(GtkApplicationWindow *window);
void desider_set_minimize_enabled(GtkApplicationWindow *window, int enabled);
void desider_set_maximize_enabled(GtkApplicationWindow *window, int enabled);
void desider_set_topbar_start(GtkApplicationWindow *window, GtkWidget *widget);
void desider_set_topbar_title_visible(GtkApplicationWindow *window, int visible);

/* ------------------------------------------------------------------------- */
/* Tab bar                                                                    */
/* ------------------------------------------------------------------------- */

typedef struct DesiderTabBar DesiderTabBar;

typedef void (*DesiderVoidCallback)(void *user_data);
typedef void (*DesiderIdCallback)(uint64_t id, void *user_data);

DesiderTabBar *desider_tabbar_new(void);
void desider_tabbar_free(DesiderTabBar *tabbar);

/* Borrowed widget; keep the handle alive while the widget is in use. */
GtkWidget *desider_tabbar_widget(DesiderTabBar *tabbar);
size_t desider_tabbar_tab_count(DesiderTabBar *tabbar);
uint64_t desider_tabbar_active(DesiderTabBar *tabbar); /* 0 = none */

uint64_t desider_tabbar_add_tab(DesiderTabBar *tabbar, const char *title);
void desider_tabbar_set_title(DesiderTabBar *tabbar,
                              uint64_t id,
                              const char *title);
void desider_tabbar_set_active(DesiderTabBar *tabbar,
                               uint64_t id,
                               int has_id);
void desider_tabbar_remove_tab(DesiderTabBar *tabbar, uint64_t id);

void desider_tabbar_connect_add(DesiderTabBar *tabbar,
                                DesiderVoidCallback callback,
                                void *user_data);
void desider_tabbar_connect_switch(DesiderTabBar *tabbar,
                                   DesiderIdCallback callback,
                                   void *user_data);
void desider_tabbar_connect_close(DesiderTabBar *tabbar,
                                  DesiderIdCallback callback,
                                  void *user_data);

/* ------------------------------------------------------------------------- */
/* Widgets                                                                    */
/* ------------------------------------------------------------------------- */

typedef struct DesiderSidebarRow DesiderSidebarRow;
typedef struct DesiderSwitch DesiderSwitch;
typedef struct DesiderCheckbox DesiderCheckbox;
typedef struct DesiderSlider DesiderSlider;
typedef struct DesiderEntry DesiderEntry;
typedef struct DesiderSpinner DesiderSpinner;

DesiderSidebarRow *desider_sidebar_row_new(const char *icon_name,
                                           const char *title);
void desider_sidebar_row_free(DesiderSidebarRow *row);
GtkWidget *desider_sidebar_row_widget(DesiderSidebarRow *row);
void desider_sidebar_row_set_selected(DesiderSidebarRow *row, int selected);
int desider_sidebar_row_is_selected(DesiderSidebarRow *row);
void desider_sidebar_row_connect_clicked(DesiderSidebarRow *row,
                                         DesiderVoidCallback callback,
                                         void *user_data);

DesiderSwitch *desider_switch_new(void);
void desider_switch_free(DesiderSwitch *toggle);
GtkWidget *desider_switch_widget(DesiderSwitch *toggle);
void desider_switch_set_active(DesiderSwitch *toggle, int active);
int desider_switch_is_active(DesiderSwitch *toggle);

typedef void (*DesiderBoolCallback)(int active, void *user_data);
void desider_switch_connect_toggled(DesiderSwitch *toggle,
                                    DesiderBoolCallback callback,
                                    void *user_data);

DesiderCheckbox *desider_checkbox_new(void);
void desider_checkbox_free(DesiderCheckbox *checkbox);
GtkWidget *desider_checkbox_widget(DesiderCheckbox *checkbox);
void desider_checkbox_set_active(DesiderCheckbox *checkbox, int active);
int desider_checkbox_is_active(DesiderCheckbox *checkbox);
void desider_checkbox_connect_toggled(DesiderCheckbox *checkbox,
                                      DesiderBoolCallback callback,
                                      void *user_data);

DesiderSlider *desider_slider_new(void);
void desider_slider_free(DesiderSlider *slider);
GtkWidget *desider_slider_widget(DesiderSlider *slider);
void desider_slider_set_range(DesiderSlider *slider, double min, double max);
void desider_slider_set_value(DesiderSlider *slider, double value);
double desider_slider_value(DesiderSlider *slider);

typedef void (*DesiderDoubleCallback)(double value, void *user_data);
void desider_slider_connect_value_changed(DesiderSlider *slider,
                                          DesiderDoubleCallback callback,
                                          void *user_data);

DesiderEntry *desider_entry_new(const char *placeholder);
void desider_entry_free(DesiderEntry *entry);
GtkWidget *desider_entry_widget(DesiderEntry *entry);
void desider_entry_set_text(DesiderEntry *entry, const char *text);
void desider_entry_set_placeholder(DesiderEntry *entry, const char *text);

typedef void (*DesiderStringCallback)(const char *text, void *user_data);
void desider_entry_connect_changed(DesiderEntry *entry,
                                   DesiderStringCallback callback,
                                   void *user_data);

DesiderSpinner *desider_spinner_new(const char *text);
void desider_spinner_free(DesiderSpinner *spinner);
GtkWidget *desider_spinner_widget(DesiderSpinner *spinner);

/* ------------------------------------------------------------------------- */
/* Dialogs                                                                    */
/* ------------------------------------------------------------------------- */

typedef struct DesiderConfirmDialog DesiderConfirmDialog;

DesiderConfirmDialog *desider_confirm_dialog_new(void);
void desider_confirm_dialog_free(DesiderConfirmDialog *dialog);
GtkWidget *desider_confirm_dialog_widget(DesiderConfirmDialog *dialog);
void desider_confirm_dialog_set_text(DesiderConfirmDialog *dialog,
                                     const char *text);
void desider_confirm_dialog_set_content(DesiderConfirmDialog *dialog,
                                        GtkWidget *widget);
void desider_confirm_dialog_set_cancel_label(DesiderConfirmDialog *dialog,
                                             const char *label);
void desider_confirm_dialog_set_confirm_label(DesiderConfirmDialog *dialog,
                                              const char *label);
void desider_confirm_dialog_set_confirm_danger(DesiderConfirmDialog *dialog,
                                               int danger);
void desider_confirm_dialog_set_cancel_visible(DesiderConfirmDialog *dialog,
                                               int visible);
void desider_confirm_dialog_set_confirm_visible(DesiderConfirmDialog *dialog,
                                                int visible);
void desider_confirm_dialog_show(DesiderConfirmDialog *dialog,
                                 const char *text);
void desider_confirm_dialog_hide(DesiderConfirmDialog *dialog);
void desider_confirm_dialog_cancel(DesiderConfirmDialog *dialog);
int desider_confirm_dialog_is_open(DesiderConfirmDialog *dialog);
void desider_confirm_dialog_connect_confirmed(DesiderConfirmDialog *dialog,
                                              DesiderVoidCallback callback,
                                              void *user_data);
void desider_confirm_dialog_connect_cancelled(DesiderConfirmDialog *dialog,
                                              DesiderVoidCallback callback,
                                              void *user_data);

/* Helpers for an existing revealer (e.g. from a custom dialog). */
void desider_dialog_show_modal(GtkRevealer *revealer);
void desider_dialog_hide_modal(GtkRevealer *revealer);
void desider_dialog_conceal_when_hidden(GtkRevealer *revealer);

/* ------------------------------------------------------------------------- */
/* Avatars and blurred wallpaper                                              */
/* ------------------------------------------------------------------------- */

/* Returned widgets are transfer-full (owned by the caller; unref when done). */
GtkWidget *desider_avatar_circle_new(GdkTexture *texture);
GtkWidget *desider_avatar_widget(const DesiderUser *user,
                                 int32_t size,
                                 const char *css_class);

/* Returns a newly referenced texture, or NULL when no avatar is available. */
GdkTexture *desider_avatar_load(const DesiderUser *user);

/* Replace the children of `container` with an avatar for `user`. */
void desider_avatar_fill(GtkBox *container, const DesiderUser *user);

typedef struct DesiderBlurredBackdrop DesiderBlurredBackdrop;

DesiderBlurredBackdrop *desider_blurred_backdrop_new(void);
void desider_blurred_backdrop_free(DesiderBlurredBackdrop *backdrop);

/* Borrowed widget; keep the handle alive while the widget is in use. */
GtkWidget *desider_blurred_backdrop_widget(DesiderBlurredBackdrop *backdrop);
void desider_blurred_backdrop_set_texture(DesiderBlurredBackdrop *backdrop,
                                          GdkTexture *texture);

/* Returns 1 on success, 0 when the blur could not be baked yet. */
int desider_blurred_backdrop_bake_blur(DesiderBlurredBackdrop *backdrop,
                                      GtkApplicationWindow *window);

#ifdef __cplusplus
}
#endif

#endif /* DESIDER_DESIDER_H */
