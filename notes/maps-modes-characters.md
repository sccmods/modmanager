# Maps, modes, characters

Map packages are in `src\system\UMDS\<name>.umd`. Session index 0 holds the map name, and the game opens the matching file when the map loads.

## Story (SinglePlayer)

| File | Display name |
|---|---|
| 01_Market | Merchant's Street Market |
| 02_Museum | Kobin's Mansion |
| 03_Airfield | Price Airfield |
| 04_FB-Coste | Diwaniya, Iraq |
| 05_WashingtonMonument | Washington Monument |
| 06_WindowlessBuilding | White Box Laboratories |
| 07_LincolnMemorial | Lincoln Memorial |
| 08_ThirdEchelon_A / _B | Third Echelon HQ |
| 09_AbandonedReservoir_A / _B | Michigan Ave. Reservoir |
| 10_StreetsAndGarden_A / _B | Downtown District |
| 11_WhiteHouse_A / _B | White House |

## Co-op story (CoopStory)

| File | Display name |
|---|---|
| C01_MafiaClub | St. Petersburg Banya |
| C02_Embassy | Russian Embassy |
| C03_Bunker | Yastreb Complex |
| C04_ResearchBase / C05_Antonov | Mozdok Grounds |

## Deniable Ops / other maps (T-prefix)

| File | Display name |
|---|---|
| T01_LumberMill | |
| T03_PrintingPress | |
| T04_ThirdEchelon | |
| T05_Docks | San Francisco, CA |
| T06_Cemetery | New Orleans, LA |
| T07_Jail | Portland, ME |
| T08_SecretLabs | Salt Lake City, UT |

## Game modes (EGameMode, Session index 3)

0 SinglePlayer · 1 Hunter · 2 CoopStory · 3 LastStand · 4 FaceOff · 5 PureStealth ("Infiltration")

## Difficulty

`[GameInfo+0x68C]` or Session index 8: 0 Rookie, 1 Normal, 2 Realistic.

## Characters

`[PlayerInfo+0x101]`: 0 = Archer (US, `CHARM-COOP-scUSA.coop_AmericanSplinter`), 1 = Kestrel (RU, `CHARM-COOP-scRU.coop_RussianSplinter`). Sam's FaceFX class is `FaceFx_Archer.Archer` style; class names start at PlayerInfo+0x30 with stride 0x14.
