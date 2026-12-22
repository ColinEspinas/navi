# The logins offered under a sign-in field.
size 1000 620
wait 1200
nobar
logins logins.csv
wait 1500
open http://tides.localhost:8950/sign-in
open http://birds.localhost:8950/
open http://ferry.localhost:8950/
open http://bread.localhost:8950/
activate 0
wait 2200
move 420 256 300
touch
wait 1200
move 420 298 400
wait 500
screen logins
wait 300
quit
