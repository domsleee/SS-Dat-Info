#include "../level_path_parse.hpp"
#include "check.hpp"
#include <cstdio>

int main() {
    using namespace levelpath;

    std::printf("level_path tests:\n");

    check(IsPlausible("data/levels/Forest/Tracks/Easy/Cloudy/shadow.qua"),
          "real level path is plausible");
    check(!IsPlausible(""), "empty string rejected");
    check(!IsPlausible(nullptr), "null rejected");
    check(!IsPlausible("Data/Levels/"), "prefix literal alone rejected (no tracks)");
    check(!IsPlausible("Saved_Data/Available_Levels.txt"),
          "unrelated levels-ish string rejected (no tracks)");
    check(!IsPlausible("\x01\x02garbage\xff"), "binary garbage rejected");

    check(!IsPlausible("Available_Levels/Forest/Soundtracks/x"),
          "near-miss rejected: levels/tracks only as SUBSTRINGS");
    check(AreaFrom("Available_Levels/Forest/Soundtracks/x") == -1,
          "...and it yields no area either");
    check(!IsPlausible("mylevels/Forest/Tracks/Easy/x"),
          "levels must start a segment");
    check(!IsPlausible("data/levelsx/Forest/Tracks/Easy/x"),
          "levels must end a segment");
    check(IsPlausible("levels/Forest/tracks/Easy/x"),
          "a segment at the very start of the string still counts");

    check(AreaFrom("data/levels/Forest/Tracks/Easy/Cloudy/shadow.qua") == 0, "area Forest");
    check(AreaFrom("data/levels/Alpine/Tracks/Hard/x") == 1, "area Alpine");
    check(AreaFrom("data/levels/village/Tracks/easy/x") == 2, "area Village (lowercase)");
    check(AreaFrom("DATA/LEVELS/VILLAGE/TRACKS/HARD/x") == 2, "area is case-insensitive");

    {
        char p[] = "data\\levels\\Alpine\\Tracks\\Medium\\x";
        check(AreaFrom(p) == 1, "backslash separators");
    }

    check(AreaFrom("data/levels/Practice/x") == 3, "Practice is area 3");
    check(AreaFrom("data/levels/Practice/Tracks/Easy/Cloudy/shadow.qua") == 3,
          "practice full path resolves");
    check(AreaFrom("data/levels/Special/x") == -1, "Special is not an area");
    check(AreaFrom("Data/Levels/") == -1, "bare prefix has no area");
    check(AreaFrom("no/paths/here") == -1, "unrelated path has no area");
    check(AreaFrom(nullptr) == -1, "null has no area");

    check(AreaFrom("Available_Levels.txt;data/levels/Forest/Tracks/Easy/x") == 0,
          "keeps scanning past a non-area levels match");

    check(AreaFrom("data/levels/village/Tracks/easy/Cloudy/shadow.qua") == 2,
          "VH path yields area Village (difficulty deliberately not exposed)");

    check(MatchOne("forest", 6, AREAS, 3) == 0, "MatchOne exact");
    check(MatchOne("Forest", 6, AREAS, 3) == 0, "MatchOne folds case");
    check(MatchOne("forestx", 7, AREAS, 3) == -1, "MatchOne rejects longer");
    check(MatchOne("fore", 4, AREAS, 3) == -1, "MatchOne rejects prefix");
    check(MatchOne("", 0, AREAS, 3) == -1, "MatchOne rejects empty");

    check(LevelIdFrom(3, "Village", "Hard") == 9, "Practice resolves to 9 despite a stale Village/Hard setup");
    check(LevelIdFrom(3, "", "") == 9, "Practice resolves to 9 with an unreadable setup");
    check(LevelIdFrom(0, "Forest", "Easy") == 0, "Forest Easy");
    check(LevelIdFrom(0, "Forest", "Medium") == 1, "Forest Medium (path can't give difficulty; setup does)");
    check(LevelIdFrom(0, "Forest", "Hard") == 2, "Forest Hard");
    check(LevelIdFrom(2, "Village", "Easy") == 6, "Village Easy");
    check(LevelIdFrom(2, "Village", "Hard") == 8, "Village Hard (path says easy; setup says Hard)");
    check(LevelIdFrom(2, "village", "hard") == 8, "case-folded setup strings");
    check(LevelIdFrom(2, "Forest", "Easy") == -1, "stale setup: its area disagrees with the path area");
    check(LevelIdFrom(0, "", "") == -1, "non-practice with an unreadable setup is unresolved");
    check(LevelIdFrom(0, "Forest", "Xyz") == -1, "unknown difficulty string is unresolved");
    check(LevelIdFrom(-1, "Forest", "Easy") == -1, "no path area => unresolved");
    check(LevelIdFrom(4, "Forest", "Easy") == -1, "out-of-range path area => unresolved");

    return FinishTests();
}
