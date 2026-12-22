# What the blocker refused on a page, in its panel.
size 1000 620
wait 1200
nobar
open http://birds.localhost:8950/ads
open http://tides.localhost:8950/
open http://ferry.localhost:8950/
open http://bread.localhost:8950/
activate 0
wait 4000
move 900 560
run show-blocking
wait 1500
screen blocker
wait 500
quit
