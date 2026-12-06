#include "../caves/menu_page.hpp"
#include "check.hpp"
#include <cstdio>
#include <cstring>
using namespace menustate;

static void SetPageEvent(const char* name, uint32_t gen) {
    std::strncpy(g_changedName, name, TAS_MENU_SCREEN_MAX - 1);
    g_changedName[TAS_MENU_SCREEN_MAX - 1] = '\0';
    g_pageGen = gen;
}

static void ResetPages() {
    g_changedName[0] = '\0';
    g_screen[0] = '\0';
    g_pageGen = 0;
    g_snapGen = 0;
}

int main() {
    std::printf("menu_stale_page tests:\n");

    ResetPages();
    check(ValidateScreen("ID_A") == TAS_MENU_RESULT_NO_MENU, "unknown page refuses a named command");
    check(ValidateScreen("") == TAS_MENU_RESULT_NO_MENU, "unknown page refuses even the wildcard");

    SetPageEvent("ID_A", 1);
    check(ValidateScreen("ID_A") == TAS_MENU_RESULT_NO_MENU, "pre-adoption cache still empty");
    check(AdoptPendingPage(), "adoption reports the pending generation");
    check(!AdoptPendingPage(), "adoption is idempotent");
    check(ValidateScreen("ID_A") == TAS_MENU_RESULT_OK, "adopted page validates");
    check(ValidateScreen("ID_B") == TAS_MENU_RESULT_STALE_PAGE, "other page is stale");
    check(ValidateScreen("") == TAS_MENU_RESULT_OK, "empty submission stays unchecked");

    SetPageEvent("ID_B", 2);
    check(ValidateScreen("ID_A") == TAS_MENU_RESULT_OK, "pre-adoption still trusts the left page");
    check(AdoptPendingPage(), "second generation adopts");
    check(ValidateScreen("ID_A") == TAS_MENU_RESULT_STALE_PAGE, "left page refused after adoption");
    check(ValidateScreen("ID_B") == TAS_MENU_RESULT_OK, "new page validates after adoption");
    check(ValidateScreen("") == TAS_MENU_RESULT_OK, "wildcard survives a page change");

    return FinishTests();
}
