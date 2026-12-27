#include <desider/desider.h>

#include <cstdio>
#include <cstring>

static int failures = 0;

#define CHECK(cond)                                                           \
    do {                                                                      \
        if (!(cond)) {                                                        \
            std::fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); \
            failures++;                                                       \
        }                                                                     \
    } while (0)

int main()
{
    CHECK(desider_c_api_version() == 1);
    CHECK(desider_version() != nullptr);

    char *config = desider_config_dir();
    CHECK(config != nullptr && std::strstr(config, "desider") != nullptr);
    desider_string_free(config);

    char *cleaned = desider_sessions_strip_desktop_codes("app %U");
    CHECK(cleaned != nullptr && std::strcmp(cleaned, "app") == 0);
    desider_string_free(cleaned);

    DesiderDesktopSession session{};
    int found = desider_sessions_parse_desktop(
        "smoke", DESIDER_SESSION_WAYLAND,
        "[Desktop Entry]\nName=Smoke\nExec=/usr/bin/smoke %U\n"
        "DesktopNames=Smoke;\n",
        &session);
    CHECK(found == 1);
    if (found == 1) {
        CHECK(std::strcmp(session.id, "smoke") == 0);
        CHECK(std::strcmp(session.cleaned_exec, "/usr/bin/smoke") == 0);
        CHECK(std::strcmp(session.current_desktop, "Smoke") == 0);
        CHECK(session.kind == DESIDER_SESSION_WAYLAND);
        desider_desktop_session_free(&session);
    }

    if (failures) {
        std::fprintf(stderr, "%d C++ API test(s) failed\n", failures);
        return 1;
    }
    std::printf("C++ API smoke test passed\n");
    return 0;
}
