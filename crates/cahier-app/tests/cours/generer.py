"""Écrit les trois cours d'essai (contenu inventé) et leurs figures. `python generer.py`"""
import json, math, struct, zlib, pathlib

ICI = pathlib.Path(__file__).parent

def png(nom, w, h, pixel):
    brut = b"".join(b"\x00" + b"".join(bytes(pixel(x, y)) for x in range(w)) for y in range(h))
    bloc = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    (ICI / nom).write_bytes(b"\x89PNG\r\n\x1a\n" + bloc(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                            + bloc(b"IDAT", zlib.compress(brut, 9)) + bloc(b"IEND", b""))

NUIT, BLANC, ROSE, GRIS = (25, 50, 91), (255, 255, 255), (193, 61, 104), (210, 212, 218)

def courbe(x, y):
    if y == 150 or x == 30: return NUIT
    fy = 150 - 120 * (1 - 0.82 ** ((x - 30) / 12)) if x >= 30 else -9
    if abs(y - fy) < 2: return ROSE
    return GRIS if y == 30 and x % 12 < 6 else BLANC

def frise(x, y):
    if 58 <= y <= 62: return NUIT
    if x % 90 in range(44, 47) and 40 <= y <= 80: return NUIT
    if x % 90 in range(38, 53) and 16 <= y <= 30: return ROSE
    return BLANC

def montage(x, y):
    bord = (x in range(40, 45) or x in range(315, 320)) and 40 <= y <= 150 or (y in range(40, 45) or y in range(145, 150)) and 40 <= x < 320
    r = math.hypot(x - 180, y - 42)
    if r < 20: return ROSE if r > 16 else BLANC
    return NUIT if bord else BLANC

png("courbe.png", 360, 170, courbe)
png("frise.png", 450, 100, frise)
png("montage.png", 360, 170, montage)

# ----- écriture des événements -----
ev = []
def t(s): ev.append({"type": "type", "text": s})
def k(key, ctrl=False, shift=False, alt=False):
    e = {"type": "key", "key": key}
    m = {n: True for n, v in (("ctrl", ctrl), ("shift", shift), ("alt", alt)) if v}
    if m: e["mods"] = m
    ev.append(e)
def enter(): k("Entrée")
def br(): k("Entrée", shift=True)
def clic(on): ev.append({"type": "click", "on": on})
def capture(n): ev.append({"type": "capture", "name": n})
def eq(s):
    """Une équation tapée comme dans Word : Alt+=, la frappe, Alt+=."""
    k("=", alt=True); t(s); k("=", alt=True)
def champ(label, v):
    clic("champ:" + label); t(v)
def titre(n): k(str(n), ctrl=True, alt=True)
def entete(matiere):
    clic("tab:Insertion"); clic("En-tête de leçon"); champ("Matière — chapitre", matiere); champ("Date", "12 / 01"); clic("ok")
def section(titre_):
    clic("tab:Insertion"); clic("Section"); champ("Titre", titre_); clic("ok"); enter()
def encadre(genre):
    clic("tab:Insertion"); clic("encadré:" + genre)
def tableau(lignes):
    clic("tab:Insertion"); clic("menu:Table"); clic(f"tableau:{len(lignes)}x{len(lignes[0])}")
    clic("tab:Création de tableau"); clic("table.header_row")
    for i, c in enumerate(c for l in lignes for c in l):
        if i: k("Tab")
        if callable(c): c()
        else: t(c)
    k("Fin", ctrl=True)
def image(nom, alt):
    clic("tab:Insertion"); clic("menu:Picture"); clic("item:Depuis un chemin…"); champ("Fichier", "$COURS/" + nom); champ("Texte de remplacement", alt); clic("ok")
def legende(s):
    clic("tab:Références"); clic("Insérer une légende"); t(s); clic("ok"); enter()
def enregistrer(nom):
    ev.append({"type": "command", "id": "file.save_as", "params": {"path": f"$DOSSIER/{nom}.dpr"}})
def exporter(nom):
    ev.append({"type": "command", "id": "file.export_pdf", "params": {"path": f"$DOSSIER/{nom}.pdf"}})
def fin(nom):
    global ev
    enregistrer(nom); exporter(nom)
    lignes = ",\n".join(json.dumps(e, ensure_ascii=False) for e in ev)
    (ICI / f"{nom}.json").write_text(f"[\n{lignes}\n]\n", encoding="utf-8", newline="\n")
    ev = []

# ===================== MATHÉMATIQUES =====================
entete("Mathématiques — Suites et dérivation")
titre(1); t("Suites numériques"); enter()
section("Suites arithmétiques et géométriques")
encadre("definition"); t("Une suite "); eq("(u_n ) "); t(" est arithmétique s'il existe un réel "); eq("r "); t(" tel que, pour tout entier "); eq("n "); t(" : "); eq("u_(n+1)=u_n+r "); enter()
t("On passe d'un terme au suivant en ajoutant toujours la même quantité. Alors :"); enter()
eq("u_n=u_0+nr "); enter()
t("- Si "); eq("r>0 "); t(", la suite est croissante ;"); enter()
t("si "); eq("r<0 "); t(", elle est décroissante ;"); enter()
t("si "); eq("r=0 "); t(", elle est constante."); enter(); enter()
encadre("formula"); t("Somme des termes : "); eq("\\sum_(k=0)^n u_k=(n+1) (u_0+u_n)/2 "); enter()
t("En particulier :"); enter()
eq("\\sum_(k=1)^n k=(n(n+1))/2 "); enter()
titre(3); t("Suites géométriques"); enter()
t("Pour une raison "); eq("q\\ne 1 "); t(" :"); enter()
eq("\\sum_(k=0)^n q^k=(1-q^(n+1))/(1-q) "); enter()
encadre("warning"); t("La formule ne vaut que si "); eq("q\\ne 1 "); t("."); enter()
t("1. Calculer la raison."); enter()
t("Écrire le terme général."); enter()
t("Conclure sur la limite :"); br(); eq("lim_(n\\rightarrow +\\infty )  q^n=0 "); t("  si "); eq("|q|<1 "); enter(); enter()
capture("maths-suites")
section("Dérivation")
t("Le nombre dérivé de "); eq("f "); t(" en "); eq("a "); t(" est la limite du taux d'accroissement :"); enter()
eq("f^' (a)=lim_(h\\rightarrow 0)  (f(a+h)-f(a))/h "); enter()
encadre("formula"); eq("y=f'(a)(x-a)+f(a) "); enter()
tableau([["Fonction", "Dérivée", "Domaine"],
         [lambda: eq("x^n "), lambda: eq("nx^(n-1) "), lambda: eq("\\doubleR ")],
         [lambda: eq("\\sqrt x  "), lambda: eq("1/(2\\sqrt x ) "), lambda: eq("]0;+\\infty [ ")],
         [lambda: eq("1/x "), lambda: eq("-1/x^2  "), lambda: eq("\\doubleR \\setminus{0} ")],
         [lambda: eq("e^x "), lambda: eq("e^x "), lambda: eq("\\doubleR ")]])
legende("dérivées usuelles")
section("Étude d'une fonction")
encadre("exercise"); t("Étudier "); eq("g(x)=x^3-3x+1 "); t(" sur "); eq("[-2;2] "); t("."); enter()
encadre("solution"); t("On dérive : "); eq("g'(x)=3x^2-3=3(x-1)(x+1) "); br(); t("Les racines sont "); eq("x_1=-1 "); t(" et "); eq("x_2=1 "); t("."); enter()
image("courbe.png", "Courbe d'une fonction croissante")
legende("allure de la courbe")
titre(2); t("Pour aller plus loin"); enter()
t("Discriminant et racines d'un trinôme :"); enter()
eq("\\Delta =b^2-4ac "); enter()
eq("x_(1,2)=(-b\\pm \\sqrt\\Delta  )/2a "); enter()
t("Primitive et aire :"); enter()
eq("\\int_0^1 x^2 dx=1/3 "); enter()
eq("f(x)={\\eqarray(x^2  &si x\\ge 0@-x &si x<0)\\close  "); enter()
t("Système à résoudre :"); enter()
eq("\\cases(2x+y=5@x-y=1) "); enter()
t("Matrice et vecteurs :"); enter()
eq("A=(\\matrix(1&2@3&4)) "); enter()
eq("u\\vec  \\cdot v\\vec  =0 "); enter()
eq("\\sqrt(n&x) =x^(1/n) "); enter()
capture("maths-fin")
ev.append({"type": "key", "key": "Origine", "mods": {"ctrl": True}})
capture("maths-debut")
fin("maths")

# ===================== HISTOIRE =====================
entete("Histoire — La cité marchande de Valbrune")
titre(1); t("Valbrune, une cité inventée"); enter()
t("La ville de Valbrune n'existe pas : ce cours sert d'essai. Elle se développe au bord d'un fleuve, l'Aure, entre 1120 et 1350."); enter()
section("La naissance de la commune")
encadre("definition"); t('Une "commune" est une association d\'habitants qui obtient le droit de s\'administrer.'); enter()
encadre("formula"); t("1137 : charte de franchises accordée par le comte Aubry II."); enter()
t("Les bourgeois obtiennent trois droits :"); enter()
t("* élire huit consuls ;"); enter()
t("lever leurs propres impôts ;"); enter()
k("Tab"); t("sur le sel et sur le vin,"); enter()
t("à l'exception des clercs."); enter()
k("Tab", shift=True); t("tenir un marché chaque samedi."); enter(); enter()
titre(3); t("Les trois pouvoirs"); enter()
t("1) Le comte garde la justice criminelle."); enter()
t("Les consuls gèrent la voirie."); enter()
t("L'évêque contrôle les écoles."); enter(); enter()
encadre("quote"); t("« Que nul ne soit saisi sans jugement de ses pairs », dit l'article quatre."); enter()
t("Extrait inventé de la charte de Valbrune"); clic("tab:Accueil"); clic("menu:Styles"); clic("style:caption"); enter()
capture("histoire-commune")
section("L'essor économique")
tableau([["Date", "Événement", "Conséquence"],
         ["1137", "Charte de franchises", "Naissance du consulat"],
         ["1182", "Pont de pierre sur l'Aure", "Le péage enrichit la ville"],
         ["1246", "Foire de la Saint-Remi", "Arrivée de marchands étrangers"],
         ["1348", "Épidémie", "Recul d'un tiers de la population"]])
legende("chronologie")
image("frise.png", "Frise chronologique")
legende("frise de Valbrune")
titre(2); t("Ce qu'il faut retenir"); enter()
t("La croissance repose sur "); k("G", ctrl=True); t("le pont"); k("G", ctrl=True); t(", "); k("I", ctrl=True); t("la foire"); k("I", ctrl=True); t(" et "); k("U", ctrl=True); t("la charte"); k("U", ctrl=True); t("."); enter()
t("On note : ville -> commune -> puissance."); enter()
encadre("warning"); t("Ne pas confondre commune et seigneurie : qu'est-ce qui les distingue ?"); enter()
t("Le XIIe siècle")
t(" voit naître la commune ; le XIVe la fragilise.")
ev.append({"type": "key", "key": "Origine", "mods": {"ctrl": True}})
capture("histoire-debut")
fin("histoire")

# ===================== PHYSIQUE-CHIMIE =====================
entete("Physique-chimie — Mouvement et transformations")
titre(1); t("Mouvement, énergie et réactions"); enter()
section("Vitesse et accélération")
encadre("definition"); t("Le vecteur vitesse moyenne entre deux instants est "); eq("v\\vec  =(\\Delta OM\\vec  )/(\\Delta t) "); br(); t("Sa valeur s'exprime en "); eq("m\\cdot s^-1 "); t("."); enter()
encadre("formula"); t("Deuxième loi de Newton : "); eq("\\sum F\\vec  =ma\\vec   "); enter()
t("Pour une chute libre sans frottement :"); enter()
eq("a\\vec  =g\\vec   "); enter()
eq("z(t)=-1/2 gt^2+v_0 t sin \\alpha  +z_0 "); enter()
eq("E_c=1/2 mv^2 "); enter()
eq("E_pp=mgz "); enter()
t("Application : "); eq("v=\\sqrt(2gh)=\\sqrt(2\\times 9,81\\times 5,0)\\approx 9,9 m\\cdot s^-1 "); enter()
image("montage.png", "Montage électrique")
legende("montage d'essai")
capture("physique-mecanique")
section("Loi de gravitation")
eq("F_(A\\/B)=G (m_A m_B)/d^2  "); enter()
t("avec "); eq("G=6,67\\times 10^-11  N\\cdot m^2\\cdot kg^-2 "); t(" et "); eq("d "); t(" en mètres."); enter()
titre(3); t("Ondes"); enter()
eq("\\lambda =c/\\nu =cT "); enter()
t("La célérité dans le vide vaut "); eq("c=3,00\\times 10^8  m\\cdot s^-1 "); t(", et la longueur d'onde "); eq("\\lambda "); t(" est en mètres."); enter()
section("Transformations chimiques")
t("Équation de combustion du méthane :"); enter()
eq("CH_4+2O_2\\rightarrow CO_2+2H_2 O "); enter()
t("Quantité de matière :"); enter()
eq("n=m/M=V/V_m  "); enter()
eq("c=n/V "); enter()
eq("[H_3 O^+ ]=10^(-pH) mol\\cdot L^-1 "); enter()
eq("(_6^14)C\\rightarrow (_7^14)N+(_-1^0)e "); enter()
tableau([["Espèce", lambda: eq("M (g\\cdot mol^-1) "), lambda: eq("n (mol) ")],
         [lambda: eq("CH_4 "), "16,0", lambda: eq("x ")],
         [lambda: eq("O_2 "), "32,0", lambda: eq("2x ")],
         [lambda: eq("CO_2 "), "44,0", lambda: eq("x ")]])
legende("tableau d'avancement simplifié")
encadre("warning"); t("Convertir les volumes en litres : "); eq("1 m^3=10^3  L "); t("."); enter()
encadre("exercise"); t("Calculer la masse d'eau formée par "); eq("n=0,50 mol "); t(" de méthane."); enter()
encadre("solution"); eq("m=2n\\times M=2\\times 0,50\\times 18=18 g ")
ev.append({"type": "key", "key": "Origine", "mods": {"ctrl": True}})
capture("physique-debut")
fin("physique")
