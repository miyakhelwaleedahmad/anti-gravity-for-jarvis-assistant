JARVIS's camera test for Windows (interface/camera in main).
This branch only carries the program. The source is in main.

jarvis-camera.exe look    one look, for JARVIS ("what do you see?"): a line of JSON.
jarvis-camera.exe see     the same, and the picture itself for JARVIS, which asks you
                          before it goes online.
jarvis-camera.exe photo   one photo ("take my picture"), kept in your Pictures
                          folder, under JARVIS.
jarvis-camera.exe learn   learns your face in ten seconds: numbers only, no picture,
                          locked with your Windows account. JARVIS asks you first.
jarvis-camera.exe who     says whether it is you in front of the camera.
jarvis-camera.exe forget  deletes what it knows of your face.
jarvis-camera.exe live    the live view, for the Camera screen of the JARVIS
                          window. It ends with that screen.
jarvis-camera.exe check   turns the camera on for a few seconds, says what this
                          PC can do and what it sees, and turns it off again.
                          It keeps and sends no picture.

Version 0.6.0, built from commit f6a04bd.
It goes into interface\dist in the JARVIS folder.
Inside it: the YOLOX-Nano model by Megvii, Apache License 2.0
(https://github.com/Megvii-BaseDetection/YOLOX).
The YuNet model by Shiqi Yu, MIT License, and the SFace model by Yaoyao Zhong
and others, Apache License 2.0 (https://github.com/opencv/opencv_zoo).
