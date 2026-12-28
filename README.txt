JARVIS's camera test for Windows (interface/camera in main).
This branch only carries the program. The source is in main.

jarvis-camera.exe look    one look, for JARVIS ("what do you see?"): a line of JSON.
jarvis-camera.exe photo   one photo ("take my picture"), kept in your Pictures
                          folder, under JARVIS.
jarvis-camera.exe live    the live view, for the Camera screen of the JARVIS
                          window. It ends with that screen.
jarvis-camera.exe check   turns the camera on for a few seconds, says what this
                          PC can do and what it sees, and turns it off again.
                          It keeps and sends no picture.

Version 0.4.0, built from commit 3b28170.
It goes into interface\dist in the JARVIS folder.
Inside it: the YOLOX-Nano model by Megvii, Apache License 2.0
(https://github.com/Megvii-BaseDetection/YOLOX).
