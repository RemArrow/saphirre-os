// The screens that programs may name, for one side of the comparison of requests: two of them, which change, go and come back.
namespace KWin
{

struct Shown
{
    explicit Shown(World *world, int number);
    TestScreen screen;
    std::unique_ptr<LogicalOutput> output;
    // Stays when the screen is gone, until every program has heard of that. It goes by itself.
    QPointer<OutputInterface> offered;
    ~Shown()
    {
        if (offered) {
            offered->remove();
        }
    }
};

Shown::Shown(World *world, int number)
    : screen(number)
    , output(std::make_unique<LogicalOutput>(&screen))
{
    output->setData(QPoint(1920 * number, 0), QSize(1920, 1080), 60000, OutputTransform::Normal, 1, QStringLiteral("a screen"));
    offered = new OutputInterface(world->display.get(), output.get());
    world->places->offer(offered);
}

void World::makeOutputs()
{
    const auto parent = display.get();
    places = new XdgOutputManagerV1Interface(parent, parent);
    order = new OutputOrderV1Interface(parent, parent);
    for (int i = 0; i < 2; ++i) {
        shown[i] = std::make_unique<Shown>(this, i);
    }
}

bool World::output(Act what, const double (&n)[6])
{
    if (what != Show) {
        return false;
    }
    const int which = n[0], a = n[2], b = n[3];
    moved = true;
    auto &it = shown[which];
    switch (int(n[1])) {
    case 0:
        if (it->output) {
            it->output->setData(QPoint(a, b), QSize(800 + 100 * (a & 3), 600), 60000 + (b & 1), OutputTransform(OutputTransform::Kind(b & 7)), n[4], wordsFor(a));
        }
        break;
    // Gone, but programs still have it. If it was, there is another one.
    case 1:
        if (it->output) {
            order->setOutputOrder({}), it->offered->remove(), it->output.reset();
        } else {
            it.reset(), it = std::make_unique<Shown>(this, which);
        }
        break;
    case 2: {
        QList<LogicalOutput *> all;
        for (const int i : {a & 1, 1 - (a & 1)}) {
            if (shown[i]->output && (b & 1 || i == which)) {
                all.append(shown[i]->output.get());
            }
        }
        order->setOutputOrder(all);
        break;
    }
    // A surface is on some of them.
    case 3:
        if (const auto on = surface(n[2], n[3])) {
            QList<OutputInterface *> all;
            for (int i = 0; i < 2; ++i) {
                if (int(n[4]) >> i & 1 && shown[i]->output) {
                    all.append(shown[i]->offered);
                }
            }
            on->setOutputs(all);
        }
        break;
    case 4:
        if (const auto &client = running[which].client) {
            client->setScaleOverride(n[4]);
        }
        break;
    }
    return true;
}

}
