# The README's first picture: the whole window, with spaces, folders,
# pinned tabs and a page, in light, then in dark.
size 1160 700
wait 1200
nobar
space sun orange Garden
open http://seeds.localhost:8950/
open http://bread.localhost:8950/
open http://market.localhost:8950/
goto 0
open http://sky.localhost:8950/
open http://birds.localhost:8950/
open http://tides.localhost:8950/3
open http://ferry.localhost:8950/
open http://bread.localhost:8950/
open http://seeds.localhost:8950/
open http://market.localhost:8950/
open http://radio.localhost:8950/
activate 0
wait 2200
pin 2                    # as in folders.txt
pin 2
pin 4
pin 5
group 2 3
folder 0 house red Kitchen
group 0 1
folder 0 folder none Outdoors
move 900 520
wait 900
screen hero
dark
wait 1500
screen hero-dark
wait 500
quit
